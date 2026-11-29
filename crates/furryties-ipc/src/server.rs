//! Multi-client async Unix domain socket IPC server with `SO_PEERCRED` peer
//! inspection, per-client token-bucket rate limiting, granular topic filtering,
//! coalescing backpressure queues, and graceful connection draining.

use crate::codec::{write_frame_with_options, FrameDecoder, FrameOptions};
use crate::peer::{AccessPolicy, AuditRecord, PeerIdentity};
use crate::protocol::{Envelope, Event, MessagePayload, Request, Response, WireFormat};
use crate::rate_limit::{ClientQuotaTable, RateLimitConfig, RateLimitDecision};
use crate::subscription::{CoalescingEventQueue, SubscriptionFilter, SubscriptionRegistry};
use crate::{IpcError, Result};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, watch, Mutex, Notify};
use tracing::{debug, info, warn};

/// Boxed future returned by request handlers.
pub type HandlerFuture = Pin<Box<dyn Future<Output = Response> + Send>>;

/// Trait implemented by services (`furrytiesd`, `furryties-compositor`) to handle IPC requests.
pub trait RequestHandler: Send + Sync + 'static {
    fn handle(&self, req: Request) -> HandlerFuture;
}

impl<F, Fut> RequestHandler for F
where
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response> + Send + 'static,
{
    fn handle(&self, req: Request) -> HandlerFuture {
        Box::pin((self)(req))
    }
}

/// Server runtime tuning and security parameters.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub socket_path: PathBuf,
    pub format: WireFormat,
    pub enable_crc32: bool,
    pub enable_compression: bool,
    pub rate_limit: RateLimitConfig,
    pub access_policy: AccessPolicy,
    pub drain_timeout: Duration,
    pub max_connections: usize,
    pub event_queue_capacity: usize,
    /// Optional POSIX mode (e.g. `0o666`) applied to the bound Unix socket file.
    pub socket_mode: Option<u32>,
}

impl ServerConfig {
    pub fn new(socket_path: impl Into<PathBuf>, format: WireFormat) -> Self {
        Self {
            socket_path: socket_path.into(),
            format,
            enable_crc32: true,
            enable_compression: true,
            rate_limit: RateLimitConfig::default(),
            access_policy: AccessPolicy::current_user(),
            drain_timeout: Duration::from_secs(3),
            max_connections: 256,
            event_queue_capacity: 128,
            socket_mode: None,
        }
    }

    pub fn frame_options(&self) -> FrameOptions {
        FrameOptions {
            format: self.format,
            enable_crc32: self.enable_crc32,
            enable_compression: self.enable_compression,
            compression_threshold: crate::codec::DEFAULT_COMPRESSION_THRESHOLD,
        }
    }
}

/// Runtime observability snapshot of an [`IpcServer`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerStats {
    pub active_connections: usize,
    pub total_accepted: u64,
    pub total_requests: u64,
    pub total_rate_limited: u64,
    pub total_unauthorized: u64,
    pub total_events_broadcast: u64,
}

/// Multi-client Unix socket server.
pub struct IpcServer {
    config: ServerConfig,
    events_tx: broadcast::Sender<Event>,
    shutdown_tx: watch::Sender<bool>,
    next_client_id: AtomicU64,
    active_connections: Arc<AtomicUsize>,
    drain_notify: Arc<Notify>,
    total_accepted: Arc<AtomicU64>,
    total_requests: Arc<AtomicU64>,
    total_rate_limited: Arc<AtomicU64>,
    total_unauthorized: Arc<AtomicU64>,
    total_events_broadcast: Arc<AtomicU64>,
    quotas: Arc<Mutex<ClientQuotaTable>>,
    subscriptions: Arc<Mutex<SubscriptionRegistry>>,
    audit_log: Arc<Mutex<Vec<AuditRecord>>>,
}

impl IpcServer {
    /// Creates a new IPC server bound to `socket_path` with sensible defaults.
    pub fn new(socket_path: impl Into<PathBuf>, format: WireFormat) -> Self {
        Self::with_config(ServerConfig::new(socket_path, format))
    }

    /// Creates a new IPC server with explicit [`ServerConfig`].
    pub fn with_config(config: ServerConfig) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let (shutdown_tx, _) = watch::channel(false);
        let quotas = ClientQuotaTable::new(config.rate_limit);
        Self {
            config,
            events_tx,
            shutdown_tx,
            next_client_id: AtomicU64::new(1),
            active_connections: Arc::new(AtomicUsize::new(0)),
            drain_notify: Arc::new(Notify::new()),
            total_accepted: Arc::new(AtomicU64::new(0)),
            total_requests: Arc::new(AtomicU64::new(0)),
            total_rate_limited: Arc::new(AtomicU64::new(0)),
            total_unauthorized: Arc::new(AtomicU64::new(0)),
            total_events_broadcast: Arc::new(AtomicU64::new(0)),
            quotas: Arc::new(Mutex::new(quotas)),
            subscriptions: Arc::new(Mutex::new(SubscriptionRegistry::default())),
            audit_log: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Returns a clone of the broadcast sender for publishing events to clients.
    pub fn event_sender(&self) -> broadcast::Sender<Event> {
        self.events_tx.clone()
    }

    /// Broadcasts an [`Event`] to all subscribed clients.
    pub fn broadcast(&self, event: Event) {
        self.total_events_broadcast.fetch_add(1, Ordering::Relaxed);
        let _ = self.events_tx.send(event);
    }

    /// Triggers graceful shutdown of the accept loop and client drain.
    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    /// Returns a snapshot of live server metrics.
    pub fn stats(&self) -> ServerStats {
        ServerStats {
            active_connections: self.active_connections.load(Ordering::Relaxed),
            total_accepted: self.total_accepted.load(Ordering::Relaxed),
            total_requests: self.total_requests.load(Ordering::Relaxed),
            total_rate_limited: self.total_rate_limited.load(Ordering::Relaxed),
            total_unauthorized: self.total_unauthorized.load(Ordering::Relaxed),
            total_events_broadcast: self.total_events_broadcast.load(Ordering::Relaxed),
        }
    }

    /// Returns a snapshot of the security audit trail.
    pub async fn audit_records(&self) -> Vec<AuditRecord> {
        self.audit_log.lock().await.clone()
    }

    /// Binds the Unix socket and serves incoming connections until shutdown,
    /// then waits up to `config.drain_timeout` for in-flight clients to close.
    pub async fn run<H: RequestHandler>(&self, handler: Arc<H>) -> Result<()> {
        prepare_socket_path(&self.config.socket_path)?;
        let listener = UnixListener::bind(&self.config.socket_path)?;
        #[cfg(unix)]
        if let Some(mode) = self.config.socket_mode {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &self.config.socket_path,
                std::fs::Permissions::from_mode(mode),
            );
        }
        info!(path = %self.config.socket_path.display(), "IPC server listening");

        let mut shutdown_rx = self.shutdown_tx.subscribe();
        let frame_opts = self.config.frame_options();

        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_ok() && *shutdown_rx.borrow() {
                        info!("IPC server shutting down; draining active clients");
                        break;
                    }
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((stream, _addr)) => {
                            let current = self.active_connections.load(Ordering::Relaxed);
                            if current >= self.config.max_connections {
                                warn!(current, max = self.config.max_connections, "rejecting IPC peer: connection cap reached");
                                drop(stream);
                                continue;
                            }

                            let client_id = self.next_client_id.fetch_add(1, Ordering::Relaxed);
                            let peer = match PeerIdentity::from_unix_stream(
                                client_id,
                                &stream,
                                &self.config.access_policy,
                            ) {
                                Ok(p) => p,
                                Err(err) => {
                                    warn!(?err, "failed to read SO_PEERCRED; dropping connection");
                                    continue;
                                }
                            };

                            self.total_accepted.fetch_add(1, Ordering::Relaxed);
                            self.active_connections.fetch_add(1, Ordering::Relaxed);

                            let ctx = ClientContext {
                                peer,
                                handler: Arc::clone(&handler),
                                events_rx: self.events_tx.subscribe(),
                                shutdown_rx: self.shutdown_tx.subscribe(),
                                frame_opts,
                                policy: self.config.access_policy.clone(),
                                quotas: Arc::clone(&self.quotas),
                                subscriptions: Arc::clone(&self.subscriptions),
                                audit_log: Arc::clone(&self.audit_log),
                                active_connections: Arc::clone(&self.active_connections),
                                drain_notify: Arc::clone(&self.drain_notify),
                                total_requests: Arc::clone(&self.total_requests),
                                total_rate_limited: Arc::clone(&self.total_rate_limited),
                                total_unauthorized: Arc::clone(&self.total_unauthorized),
                                event_queue_capacity: self.config.event_queue_capacity,
                            };

                            tokio::spawn(async move {
                                handle_client(stream, ctx).await;
                            });
                        }
                        Err(err) => {
                            warn!(?err, "failed to accept IPC client");
                        }
                    }
                }
            }
        }

        // Wait for graceful drain up to configured timeout.
        let deadline = Instant::now() + self.config.drain_timeout;
        while self.active_connections.load(Ordering::Relaxed) > 0 {
            let now = Instant::now();
            if now >= deadline {
                warn!(
                    remaining = self.active_connections.load(Ordering::Relaxed),
                    "IPC server drain timeout reached"
                );
                break;
            }
            let _ = tokio::time::timeout(deadline - now, self.drain_notify.notified()).await;
        }

        let _ = std::fs::remove_file(&self.config.socket_path);
        Ok(())
    }
}

struct ClientContext<H> {
    peer: PeerIdentity,
    handler: Arc<H>,
    events_rx: broadcast::Receiver<Event>,
    shutdown_rx: watch::Receiver<bool>,
    frame_opts: FrameOptions,
    policy: AccessPolicy,
    quotas: Arc<Mutex<ClientQuotaTable>>,
    subscriptions: Arc<Mutex<SubscriptionRegistry>>,
    audit_log: Arc<Mutex<Vec<AuditRecord>>>,
    active_connections: Arc<AtomicUsize>,
    drain_notify: Arc<Notify>,
    total_requests: Arc<AtomicU64>,
    total_rate_limited: Arc<AtomicU64>,
    total_unauthorized: Arc<AtomicU64>,
    event_queue_capacity: usize,
}

fn prepare_socket_path(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn handle_client<H: RequestHandler>(stream: UnixStream, mut ctx: ClientContext<H>) {
    let (mut reader, mut writer) = stream.into_split();
    let mut decoder = FrameDecoder::new();
    let mut filter = SubscriptionFilter::none();
    let mut event_queue = CoalescingEventQueue::new(ctx.event_queue_capacity);

    loop {
        // Flush any queued coalesced events first.
        while let Some(ev) = event_queue.pop() {
            let env = Envelope::event(ev);
            if write_frame_with_options(&mut writer, &env, ctx.frame_opts)
                .await
                .is_err()
            {
                break;
            }
            filter.record_delivered();
        }

        tokio::select! {
            changed = ctx.shutdown_rx.changed() => {
                if changed.is_ok() && *ctx.shutdown_rx.borrow() {
                    break;
                }
            }
            ev = ctx.events_rx.recv(), if filter.is_subscribed() => {
                match ev {
                    Ok(event) => {
                        if filter.matches(&event) {
                            event_queue.push(event);
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        filter.record_dropped(skipped);
                        debug!(client_id = ctx.peer.client_id, skipped, "IPC client lagged behind broadcast events");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            frame_res = decoder.read_next(&mut reader) => {
                match frame_res {
                    Ok(env) => {
                        if let MessagePayload::Request(req) = env.payload {
                            ctx.total_requests.fetch_add(1, Ordering::Relaxed);

                            // Handle zero-overhead Heartbeat directly.
                            if let Request::Heartbeat { client_timestamp_ms } = req {
                                let ack = Envelope::response(
                                    env.correlation_id,
                                    Response::HeartbeatAck {
                                        client_timestamp_ms,
                                        server_timestamp_ms: unix_now_ms(),
                                    },
                                );
                                if write_frame_with_options(&mut writer, &ack, ctx.frame_opts).await.is_err() {
                                    break;
                                }
                                continue;
                            }

                            // Enforce per-peer rate limit.
                            let decision = {
                                let mut table = ctx.quotas.lock().await;
                                table.check(ctx.peer.client_id, &req, Instant::now())
                            };
                            if let RateLimitDecision::Throttled { retry_after_ms } = decision {
                                ctx.total_rate_limited.fetch_add(1, Ordering::Relaxed);
                                let resp = Envelope::response(
                                    env.correlation_id,
                                    Response::Error(format!(
                                        "rate limit exceeded; retry after {retry_after_ms}ms"
                                    )),
                                );
                                if write_frame_with_options(&mut writer, &resp, ctx.frame_opts).await.is_err() {
                                    break;
                                }
                                continue;
                            }

                            // Enforce SO_PEERCRED access policy.
                            if let Err(reason) = ctx.policy.authorize(&ctx.peer, &req) {
                                ctx.total_unauthorized.fetch_add(1, Ordering::Relaxed);
                                {
                                    let mut log = ctx.audit_log.lock().await;
                                    if log.len() >= 1024 {
                                        log.remove(0);
                                    }
                                    log.push(AuditRecord::new(&ctx.peer, &req, false, Some(reason.clone())));
                                }
                                let resp = Envelope::response(env.correlation_id, Response::Error(reason));
                                if write_frame_with_options(&mut writer, &resp, ctx.frame_opts).await.is_err() {
                                    break;
                                }
                                continue;
                            }

                            // Handle bus subscription commands locally on the connection.
                            match req {
                                Request::Subscribe => {
                                    filter.set_allow_all();
                                    ctx.subscriptions.lock().await.register(
                                        ctx.peer.client_id,
                                        crate::subscription::TopicBitset::all(),
                                    );
                                    let resp = Envelope::response(env.correlation_id, Response::Subscribed);
                                    if write_frame_with_options(&mut writer, &resp, ctx.frame_opts).await.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                Request::SubscribeTopics(topics) => {
                                    filter = SubscriptionFilter::only(topics);
                                    let active = filter.active_topics();
                                    ctx.subscriptions.lock().await.register(
                                        ctx.peer.client_id,
                                        crate::subscription::TopicBitset::from_topics(active.iter().copied()),
                                    );
                                    let resp = Envelope::response(
                                        env.correlation_id,
                                        Response::SubscribedTopics(active),
                                    );
                                    if write_frame_with_options(&mut writer, &resp, ctx.frame_opts).await.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                Request::UnsubscribeTopics(topics) => {
                                    filter.remove_topics(topics);
                                    let active = filter.active_topics();
                                    ctx.subscriptions.lock().await.register(
                                        ctx.peer.client_id,
                                        crate::subscription::TopicBitset::from_topics(active.iter().copied()),
                                    );
                                    let resp = Envelope::response(
                                        env.correlation_id,
                                        Response::SubscribedTopics(active),
                                    );
                                    if write_frame_with_options(&mut writer, &resp, ctx.frame_opts).await.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                other => {
                                    if other.requires_elevated_peer() {
                                        let mut log = ctx.audit_log.lock().await;
                                        if log.len() >= 1024 {
                                            log.remove(0);
                                        }
                                        log.push(AuditRecord::new(&ctx.peer, &other, true, None));
                                    }
                                    let resp_payload = ctx.handler.handle(other).await;
                                    let resp_env = Envelope::response(env.correlation_id, resp_payload);
                                    if write_frame_with_options(&mut writer, &resp_env, ctx.frame_opts).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Err(IpcError::UnexpectedEof) => break,
                    Err(err) => {
                        debug!(client_id = ctx.peer.client_id, ?err, "IPC client read error");
                        break;
                    }
                }
            }
        }
    }

    ctx.quotas.lock().await.remove_client(ctx.peer.client_id);
    ctx.subscriptions
        .lock()
        .await
        .unregister(ctx.peer.client_id);
    ctx.active_connections.fetch_sub(1, Ordering::Relaxed);
    ctx.drain_notify.notify_waiters();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{ClientConfig, IpcClient};
    use crate::types::PerformanceProfile;

    #[tokio::test]
    async fn server_client_rpc_and_broadcast() {
        let sock = std::env::temp_dir().join(format!("furryties-ipc-test-{}.sock", uuid::Uuid::new_v4()));
        let server = Arc::new(IpcServer::new(&sock, WireFormat::Json));
        let server_bg = Arc::clone(&server);

        let handle = tokio::spawn(async move {
            let handler = Arc::new(|req: Request| async move {
                match req {
                    Request::Ping => Response::Pong { uptime_secs: 123 },
                    Request::SetProfile(_) => Response::Ok,
                    _ => Response::Error("unsupported".into()),
                }
            });
            server_bg.run(handler).await.unwrap();
        });

        tokio::time::sleep(Duration::from_millis(80)).await;

        let client = IpcClient::connect(ClientConfig::new(&sock));
        client.wait_connected(Duration::from_secs(2)).await.unwrap();
        let mut events = client.subscribe_events();

        let pong = client.request(Request::Ping).await.unwrap();
        assert_eq!(pong, Response::Pong { uptime_secs: 123 });

        server.broadcast(Event::ProfileChanged(PerformanceProfile::Gaming));
        let ev = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ev, Event::ProfileChanged(PerformanceProfile::Gaming));

        client.shutdown().await;
        server.shutdown();
        let _ = handle.await;
    }
}
