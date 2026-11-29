//! Async Unix domain socket IPC client with jittered exponential-backoff
//! reconnect, concurrent request pipelining, automatic topic re-subscription,
//! heartbeat RTT monitoring, and streaming `FrameDecoder` I/O.

use crate::app_types::ClientHealthReport;
use crate::codec::{read_frame, write_frame, write_frame_with_options, FrameDecoder, FrameOptions};
use crate::protocol::{Envelope, Event, MessagePayload, Request, Response, WireFormat};
use crate::reconnect::{BackoffPolicy, ConnectionLifecycle, HeartbeatMonitor, ReconnectState};
use crate::subscription::EventTopic;
use crate::{IpcError, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc, oneshot, watch, Mutex};
use tracing::{debug, warn};

/// Configuration for [`IpcClient`].
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub socket_path: PathBuf,
    pub format: WireFormat,
    pub request_timeout: Duration,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub auto_subscribe: bool,
    pub subscribed_topics: Vec<EventTopic>,
    pub enable_crc32: bool,
    pub enable_compression: bool,
    pub heartbeat_interval: Duration,
    pub max_missed_heartbeats: u32,
    pub max_in_flight: usize,
}

impl ClientConfig {
    pub fn new(socket_path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.into(),
            format: WireFormat::Json,
            request_timeout: Duration::from_secs(5),
            initial_backoff: Duration::from_millis(120),
            max_backoff: Duration::from_secs(5),
            auto_subscribe: true,
            subscribed_topics: Vec::new(),
            enable_crc32: true,
            enable_compression: true,
            heartbeat_interval: Duration::from_secs(5),
            max_missed_heartbeats: 3,
            max_in_flight: 256,
        }
    }

    pub fn with_format(mut self, format: WireFormat) -> Self {
        self.format = format;
        self
    }

    pub fn with_topics(mut self, topics: Vec<EventTopic>) -> Self {
        self.auto_subscribe = true;
        self.subscribed_topics = topics;
        self
    }

    pub fn frame_options(&self) -> FrameOptions {
        FrameOptions {
            format: self.format,
            enable_crc32: self.enable_crc32,
            enable_compression: self.enable_compression,
            compression_threshold: crate::codec::DEFAULT_COMPRESSION_THRESHOLD,
        }
    }

    pub fn backoff_policy(&self) -> BackoffPolicy {
        BackoffPolicy {
            initial_delay: self.initial_backoff,
            max_delay: self.max_backoff,
            ..BackoffPolicy::default()
        }
    }
}

enum ClientCommand {
    Send {
        envelope: Envelope,
        deadline: Instant,
        reply: oneshot::Sender<Result<Response>>,
    },
    UpdateTopics {
        topics: Vec<EventTopic>,
        reply: oneshot::Sender<Result<Response>>,
    },
    Shutdown,
}

struct PendingRequest {
    reply: oneshot::Sender<Result<Response>>,
    deadline: Instant,
}

/// Shared concurrent in-flight correlation map with deadline sweeping.
#[derive(Default)]
struct InFlightMap {
    entries: HashMap<u64, PendingRequest>,
}

impl InFlightMap {
    fn insert(&mut self, id: u64, reply: oneshot::Sender<Result<Response>>, deadline: Instant) {
        self.entries.insert(id, PendingRequest { reply, deadline });
    }

    fn complete(&mut self, id: u64, response: Result<Response>) -> bool {
        if let Some(entry) = self.entries.remove(&id) {
            let _ = entry.reply.send(response);
            true
        } else {
            false
        }
    }

    fn sweep_expired(&mut self, now: Instant) -> usize {
        let expired_ids: Vec<u64> = self
            .entries
            .iter()
            .filter(|(_, p)| now >= p.deadline)
            .map(|(&id, _)| id)
            .collect();
        let count = expired_ids.len();
        for id in expired_ids {
            if let Some(entry) = self.entries.remove(&id) {
                let _ = entry.reply.send(Err(IpcError::Timeout(0)));
            }
        }
        count
    }

    fn fail_all(&mut self) {
        for (_, entry) in self.entries.drain() {
            let _ = entry.reply.send(Err(IpcError::NotConnected));
        }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Atomic counters powering [`ClientHealthReport`].
#[derive(Default)]
struct ClientTelemetry {
    reconnect_attempts: AtomicU64,
    frames_sent: AtomicU64,
    frames_received: AtomicU64,
    bytes_sent: AtomicU64,
    bytes_received: AtomicU64,
}

/// Asynchronous client for communicating with `furrytiesd` or `furryties-compositor`.
#[derive(Clone)]
pub struct IpcClient {
    cmd_tx: mpsc::Sender<ClientCommand>,
    events_tx: broadcast::Sender<Event>,
    lifecycle_rx: watch::Receiver<ConnectionLifecycle>,
    health: Arc<Mutex<ClientHealthReport>>,
    telemetry: Arc<ClientTelemetry>,
    next_id: Arc<AtomicU64>,
    request_timeout: Duration,
}

impl IpcClient {
    /// Spawns a background connection manager that connects to the Unix socket
    /// and automatically reconnects with jittered exponential backoff.
    pub fn connect(config: ClientConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ClientCommand>(config.max_in_flight.max(64));
        let (events_tx, _) = broadcast::channel::<Event>(512);
        let (lifecycle_tx, lifecycle_rx) = watch::channel(ConnectionLifecycle::Disconnected);
        let health = Arc::new(Mutex::new(ClientHealthReport::default()));
        let telemetry = Arc::new(ClientTelemetry::default());
        let events_clone = events_tx.clone();
        let health_clone = Arc::clone(&health);
        let telemetry_clone = Arc::clone(&telemetry);
        let timeout = config.request_timeout;

        tokio::spawn(async move {
            connection_loop(
                config,
                cmd_rx,
                events_clone,
                lifecycle_tx,
                health_clone,
                telemetry_clone,
            )
            .await;
        });

        Self {
            cmd_tx,
            events_tx,
            lifecycle_rx,
            health,
            telemetry,
            next_id: Arc::new(AtomicU64::new(1)),
            request_timeout: timeout,
        }
    }

    /// Performs a single one-shot request/response without spawning a persistent loop.
    pub async fn oneshot(
        socket_path: impl Into<PathBuf>,
        request: Request,
        format: WireFormat,
        timeout: Duration,
    ) -> Result<Response> {
        let path = socket_path.into();
        let fut = async move {
            let mut stream = UnixStream::connect(&path).await?;
            let env = Envelope::request(1, request);
            write_frame(&mut stream, &env, format).await?;
            let reply = read_frame(&mut stream).await?;
            match reply.payload {
                MessagePayload::Response(Response::Error(msg)) => Err(IpcError::RemoteError(msg)),
                MessagePayload::Response(resp) => Ok(resp),
                other => Err(IpcError::RemoteError(format!(
                    "unexpected payload in response: {other:?}"
                ))),
            }
        };

        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| IpcError::Timeout(timeout.as_millis() as u64))?
    }

    /// Sends a request over the managed connection using default timeout.
    pub async fn request(&self, req: Request) -> Result<Response> {
        self.request_with_timeout(req, self.request_timeout).await
    }

    /// Sends a request with a per-call timeout override (supports concurrent pipelining).
    pub async fn request_with_timeout(
        &self,
        req: Request,
        timeout: Duration,
    ) -> Result<Response> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let env = Envelope::request(id, req);
        let (reply_tx, reply_rx) = oneshot::channel();
        let deadline = Instant::now() + timeout;

        self.cmd_tx
            .send(ClientCommand::Send {
                envelope: env,
                deadline,
                reply: reply_tx,
            })
            .await
            .map_err(|_| IpcError::ChannelClosed)?;

        let res = tokio::time::timeout(timeout, reply_rx)
            .await
            .map_err(|_| IpcError::Timeout(timeout.as_millis() as u64))?
            .map_err(|_| IpcError::ChannelClosed)??;

        match res {
            Response::Error(msg) => Err(IpcError::RemoteError(msg)),
            other => Ok(other),
        }
    }

    /// Updates the client's server-side topic subscription list and persists it
    /// across automatic reconnects.
    pub async fn subscribe_topics(&self, topics: Vec<EventTopic>) -> Result<Response> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(ClientCommand::UpdateTopics {
                topics,
                reply: reply_tx,
            })
            .await
            .map_err(|_| IpcError::ChannelClosed)?;

        tokio::time::timeout(self.request_timeout, reply_rx)
            .await
            .map_err(|_| IpcError::Timeout(self.request_timeout.as_millis() as u64))?
            .map_err(|_| IpcError::ChannelClosed)?
    }

    /// Returns a broadcast receiver for asynchronous server events.
    pub fn subscribe_events(&self) -> broadcast::Receiver<Event> {
        self.events_tx.subscribe()
    }

    /// Returns the current connection lifecycle phase.
    pub fn lifecycle(&self) -> ConnectionLifecycle {
        *self.lifecycle_rx.borrow()
    }

    /// Waits until the client reaches [`ConnectionLifecycle::Connected`] or times out.
    pub async fn wait_connected(&self, timeout: Duration) -> Result<()> {
        let mut rx = self.lifecycle_rx.clone();
        if *rx.borrow() == ConnectionLifecycle::Connected {
            return Ok(());
        }
        tokio::time::timeout(timeout, async move {
            loop {
                if rx.changed().await.is_err() {
                    return Err(IpcError::ChannelClosed);
                }
                if *rx.borrow() == ConnectionLifecycle::Connected {
                    return Ok(());
                }
            }
        })
        .await
        .map_err(|_| IpcError::Timeout(timeout.as_millis() as u64))?
    }

    /// Bounded retry/backoff helper that waits for the background connector to establish
    /// an active session across up to `max_attempts` intervals (useful at graphical session boot).
    pub async fn wait_ready_bounded(
        &self,
        max_attempts: u32,
        initial_delay: Duration,
        max_delay: Duration,
    ) -> Result<()> {
        let mut delay = initial_delay.max(Duration::from_millis(25));
        let cap = max_delay.max(delay);
        for attempt in 1..=max_attempts.max(1) {
            if self.lifecycle() == ConnectionLifecycle::Connected {
                return Ok(());
            }
            if self.wait_connected(delay).await.is_ok() {
                return Ok(());
            }
            debug!(attempt, max_attempts, "waiting for IPC server readiness");
            delay = Duration::from_secs_f64((delay.as_secs_f64() * 1.6).min(cap.as_secs_f64()));
        }
        Err(IpcError::NotConnected)
    }

    /// Returns a diagnostic snapshot of client health and RTT telemetry.
    pub async fn health_report(&self) -> ClientHealthReport {
        let mut report = self.health.lock().await.clone();
        report.connected = self.lifecycle() == ConnectionLifecycle::Connected;
        report.reconnect_attempts = self.telemetry.reconnect_attempts.load(Ordering::Relaxed);
        report.frames_sent = self.telemetry.frames_sent.load(Ordering::Relaxed);
        report.frames_received = self.telemetry.frames_received.load(Ordering::Relaxed);
        report.bytes_sent = self.telemetry.bytes_sent.load(Ordering::Relaxed);
        report.bytes_received = self.telemetry.bytes_received.load(Ordering::Relaxed);
        report
    }

    /// Cleanly terminates the background connection loop.
    pub async fn shutdown(&self) {
        let _ = self.cmd_tx.send(ClientCommand::Shutdown).await;
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn send_initial_subscription(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    auto_subscribe: bool,
    topics: &[EventTopic],
    opts: FrameOptions,
    telemetry: &ClientTelemetry,
) -> Result<()> {
    if !auto_subscribe && topics.is_empty() {
        return Ok(());
    }
    let req = if topics.is_empty() {
        Request::Subscribe
    } else {
        Request::SubscribeTopics(topics.to_vec())
    };
    let env = Envelope::request(0, req);
    let written = write_frame_with_options(writer, &env, opts).await?;
    telemetry.frames_sent.fetch_add(1, Ordering::Relaxed);
    telemetry
        .bytes_sent
        .fetch_add(written as u64, Ordering::Relaxed);
    Ok(())
}

async fn connection_loop(
    config: ClientConfig,
    mut cmd_rx: mpsc::Receiver<ClientCommand>,
    events_tx: broadcast::Sender<Event>,
    lifecycle_tx: watch::Sender<ConnectionLifecycle>,
    health: Arc<Mutex<ClientHealthReport>>,
    telemetry: Arc<ClientTelemetry>,
) {
    let mut reconnect = ReconnectState::new(config.backoff_policy());
    let mut active_topics = config.subscribed_topics.clone();
    let frame_opts = config.frame_options();
    let mut internal_corr_id: u64 = 1u64 << 62;

    loop {
        if !reconnect.can_attempt(Instant::now()) {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        }
        reconnect.begin_attempt();
        telemetry.reconnect_attempts.fetch_add(1, Ordering::Relaxed);
        let _ = lifecycle_tx.send(reconnect.lifecycle());

        match UnixStream::connect(&config.socket_path).await {
            Ok(stream) => {
                debug!(path = %config.socket_path.display(), "connected to IPC server");
                let (mut reader, mut writer) = stream.into_split();

                if let Err(err) = send_initial_subscription(
                    &mut writer,
                    config.auto_subscribe,
                    &active_topics,
                    frame_opts,
                    &telemetry,
                )
                .await
                {
                    warn!(?err, "failed to send auto-subscribe handshake");
                    let wait = reconnect.record_failure(err.to_string());
                    let _ = lifecycle_tx.send(reconnect.lifecycle());
                    tokio::time::sleep(wait).await;
                    continue;
                }

                reconnect.record_success();
                let _ = lifecycle_tx.send(ConnectionLifecycle::Connected);

                let pending = Arc::new(Mutex::new(InFlightMap::default()));
                let pending_reader = Arc::clone(&pending);
                let events_reader = events_tx.clone();
                let telemetry_reader = Arc::clone(&telemetry);
                let (hb_ack_tx, mut hb_ack_rx) = mpsc::channel::<u64>(16);

                let read_task = tokio::spawn(async move {
                    let mut decoder = FrameDecoder::new();
                    loop {
                        let prev_buf = decoder.buffered_len();
                        match decoder.read_next(&mut reader).await {
                            Ok(env) => {
                                telemetry_reader.frames_received.fetch_add(1, Ordering::Relaxed);
                                telemetry_reader
                                    .bytes_received
                                    .fetch_add(prev_buf.max(16) as u64, Ordering::Relaxed);
                                match env.payload {
                                    MessagePayload::Response(Response::HeartbeatAck {
                                        client_timestamp_ms,
                                        ..
                                    }) => {
                                        let _ = hb_ack_tx.try_send(client_timestamp_ms);
                                    }
                                    MessagePayload::Response(resp) => {
                                        if env.correlation_id != 0 {
                                            pending_reader
                                                .lock()
                                                .await
                                                .complete(env.correlation_id, Ok(resp));
                                        }
                                    }
                                    MessagePayload::Event(ev) => {
                                        let _ = events_reader.send(ev);
                                    }
                                    MessagePayload::Request(_) => {}
                                }
                            }
                            Err(err) => {
                                debug!(?err, "IPC reader disconnected");
                                break;
                            }
                        }
                    }
                });

                let mut hb = HeartbeatMonitor::new(
                    config.heartbeat_interval,
                    config.max_missed_heartbeats,
                );
                let mut hb_tick = tokio::time::interval(config.heartbeat_interval);
                hb_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                // Consume immediate first tick.
                hb_tick.tick().await;

                let mut sweep_tick = tokio::time::interval(Duration::from_millis(250));
                let mut awaiting_hb: Option<(u64, Instant)> = None;
                let mut closed = false;

                loop {
                    tokio::select! {
                        maybe_cmd = cmd_rx.recv() => {
                            match maybe_cmd {
                                None | Some(ClientCommand::Shutdown) => {
                                    closed = true;
                                    break;
                                }
                                Some(ClientCommand::UpdateTopics { topics, reply }) => {
                                    active_topics = topics.clone();
                                    internal_corr_id = internal_corr_id.wrapping_add(1);
                                    let cid = internal_corr_id;
                                    let env = Envelope::request(cid, Request::SubscribeTopics(topics));
                                    pending.lock().await.insert(cid, reply, Instant::now() + config.request_timeout);
                                    match write_frame_with_options(&mut writer, &env, frame_opts).await {
                                        Ok(n) => {
                                            telemetry.frames_sent.fetch_add(1, Ordering::Relaxed);
                                            telemetry.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                                        }
                                        Err(err) => {
                                            pending.lock().await.complete(cid, Err(err));
                                            break;
                                        }
                                    }
                                }
                                Some(ClientCommand::Send { envelope, deadline, reply }) => {
                                    let cid = envelope.correlation_id;
                                    pending.lock().await.insert(cid, reply, deadline);
                                    match write_frame_with_options(&mut writer, &envelope, frame_opts).await {
                                        Ok(n) => {
                                            telemetry.frames_sent.fetch_add(1, Ordering::Relaxed);
                                            telemetry.bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                                        }
                                        Err(err) => {
                                            pending.lock().await.complete(cid, Err(err));
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        Some(ts_ms) = hb_ack_rx.recv() => {
                            if let Some((sent_ts, sent_at)) = awaiting_hb.take() {
                                if sent_ts == ts_ms {
                                    hb.on_pong_received(sent_at.elapsed());
                                    let mut h = health.lock().await;
                                    h.last_rtt_ms = hb.last_rtt_ms();
                                    h.avg_rtt_ms = hb.avg_rtt_ms();
                                }
                            }
                        }
                        _ = hb_tick.tick() => {
                            if awaiting_hb.is_some() && hb.on_timeout() {
                                warn!("IPC heartbeat timeout threshold reached; reconnecting");
                                break;
                            }
                            let now_ms = unix_now_ms();
                            let env = Envelope::request(0, Request::Heartbeat { client_timestamp_ms: now_ms });
                            hb.on_ping_sent(Instant::now());
                            awaiting_hb = Some((now_ms, Instant::now()));
                            if write_frame_with_options(&mut writer, &env, frame_opts).await.is_err() {
                                break;
                            }
                        }
                        _ = sweep_tick.tick() => {
                            let mut guard = pending.lock().await;
                            guard.sweep_expired(Instant::now());
                            health.lock().await.in_flight_requests = guard.len();
                            if read_task.is_finished() {
                                break;
                            }
                        }
                    }
                }

                read_task.abort();
                pending.lock().await.fail_all();
                health.lock().await.in_flight_requests = 0;

                if closed {
                    reconnect.mark_closed();
                    let _ = lifecycle_tx.send(ConnectionLifecycle::Closed);
                    break;
                }

                let wait = reconnect.record_failure("peer disconnected");
                let _ = lifecycle_tx.send(reconnect.lifecycle());
                tokio::time::sleep(wait).await;
            }
            Err(err) => {
                debug!(?err, path = %config.socket_path.display(), "IPC connect failed; backing off");
                let wait = reconnect.record_failure(err.to_string());
                let _ = lifecycle_tx.send(reconnect.lifecycle());
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    maybe_cmd = cmd_rx.recv() => {
                        match maybe_cmd {
                            Some(ClientCommand::Send { reply, .. }) => {
                                let _ = reply.send(Err(IpcError::NotConnected));
                            }
                            Some(ClientCommand::UpdateTopics { topics, reply }) => {
                                active_topics = topics;
                                let _ = reply.send(Err(IpcError::NotConnected));
                            }
                            Some(ClientCommand::Shutdown) | None => {
                                reconnect.mark_closed();
                                let _ = lifecycle_tx.send(ConnectionLifecycle::Closed);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}
