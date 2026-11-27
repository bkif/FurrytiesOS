//! Async Unix domain socket IPC client with exponential-backoff reconnect
//! and broadcast event subscription.

use crate::codec::{read_frame, write_frame};
use crate::protocol::{Envelope, Event, MessagePayload, Request, Response, WireFormat};
use crate::{IpcError, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc, oneshot, Mutex};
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
}

impl ClientConfig {
    pub fn new(socket_path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.into(),
            format: WireFormat::Json,
            request_timeout: Duration::from_secs(5),
            initial_backoff: Duration::from_millis(150),
            max_backoff: Duration::from_secs(5),
            auto_subscribe: true,
        }
    }
}

struct OutboundCommand {
    envelope: Envelope,
    reply: oneshot::Sender<Result<Response>>,
}

/// Asynchronous client for communicating with `onyxd` or `onyx-compositor`.
#[derive(Clone)]
pub struct IpcClient {
    cmd_tx: mpsc::Sender<OutboundCommand>,
    events_tx: broadcast::Sender<Event>,
    next_id: Arc<AtomicU64>,
    request_timeout: Duration,
}

impl IpcClient {
    /// Spawns a background connection manager that connects to the Unix socket
    /// and automatically reconnects with exponential backoff on disconnect.
    pub fn connect(config: ClientConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<OutboundCommand>(128);
        let (events_tx, _) = broadcast::channel::<Event>(256);
        let events_clone = events_tx.clone();
        let timeout = config.request_timeout;

        tokio::spawn(async move {
            connection_loop(config, cmd_rx, events_clone).await;
        });

        Self {
            cmd_tx,
            events_tx,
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

    /// Sends a request over the managed connection and awaits its response.
    pub async fn request(&self, req: Request) -> Result<Response> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let env = Envelope::request(id, req);
        let (reply_tx, reply_rx) = oneshot::channel();

        self.cmd_tx
            .send(OutboundCommand {
                envelope: env,
                reply: reply_tx,
            })
            .await
            .map_err(|_| IpcError::ChannelClosed)?;

        let res = tokio::time::timeout(self.request_timeout, reply_rx)
            .await
            .map_err(|_| IpcError::Timeout(self.request_timeout.as_millis() as u64))?
            .map_err(|_| IpcError::ChannelClosed)??;

        match res {
            Response::Error(msg) => Err(IpcError::RemoteError(msg)),
            other => Ok(other),
        }
    }

    /// Returns a broadcast receiver for asynchronous server events.
    pub fn subscribe_events(&self) -> broadcast::Receiver<Event> {
        self.events_tx.subscribe()
    }
}

async fn connection_loop(
    config: ClientConfig,
    mut cmd_rx: mpsc::Receiver<OutboundCommand>,
    events_tx: broadcast::Sender<Event>,
) {
    let mut backoff = config.initial_backoff;

    loop {
        match UnixStream::connect(&config.socket_path).await {
            Ok(stream) => {
                debug!(path = %config.socket_path.display(), "connected to IPC server");
                backoff = config.initial_backoff;
                let (mut reader, mut writer) = stream.into_split();

                if config.auto_subscribe {
                    let sub_env = Envelope::request(0, Request::Subscribe);
                    if let Err(err) = write_frame(&mut writer, &sub_env, config.format).await {
                        warn!(?err, "failed to send auto-subscribe");
                        continue;
                    }
                }

                let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Response>>>>> =
                    Arc::new(Mutex::new(HashMap::new()));
                let pending_reader = Arc::clone(&pending);
                let events_reader = events_tx.clone();

                let read_task = tokio::spawn(async move {
                    loop {
                        match read_frame(&mut reader).await {
                            Ok(env) => match env.payload {
                                MessagePayload::Response(resp) => {
                                    if env.correlation_id != 0 {
                                        if let Some(tx) =
                                            pending_reader.lock().await.remove(&env.correlation_id)
                                        {
                                            let _ = tx.send(Ok(resp));
                                        }
                                    }
                                }
                                MessagePayload::Event(ev) => {
                                    let _ = events_reader.send(ev);
                                }
                                MessagePayload::Request(_) => {}
                            },
                            Err(err) => {
                                debug!(?err, "IPC reader disconnected");
                                break;
                            }
                        }
                    }
                });

                let mut closed = false;
                loop {
                    tokio::select! {
                        maybe_cmd = cmd_rx.recv() => {
                            let Some(cmd) = maybe_cmd else {
                                closed = true;
                                break;
                            };
                            let id = cmd.envelope.correlation_id;
                            pending.lock().await.insert(id, cmd.reply);
                            if let Err(err) = write_frame(&mut writer, &cmd.envelope, config.format).await {
                                if let Some(tx) = pending.lock().await.remove(&id) {
                                    let _ = tx.send(Err(err));
                                }
                                break;
                            }
                        }
                        _ = tokio::time::sleep(Duration::from_millis(50)), if read_task.is_finished() => {
                            break;
                        }
                    }
                }

                read_task.abort();
                let mut guard = pending.lock().await;
                for (_, tx) in guard.drain() {
                    let _ = tx.send(Err(IpcError::NotConnected));
                }

                if closed {
                    break;
                }
            }
            Err(err) => {
                debug!(?err, path = %config.socket_path.display(), "IPC connect failed; backing off");
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    maybe_cmd = cmd_rx.recv() => {
                        match maybe_cmd {
                            Some(cmd) => {
                                let _ = cmd.reply.send(Err(IpcError::NotConnected));
                            }
                            None => break,
                        }
                    }
                }
                backoff = (backoff * 2).min(config.max_backoff);
            }
        }
    }
}
