//! Multi-client async Unix domain socket IPC server with graceful shutdown.

use crate::codec::{read_frame, write_frame};
use crate::protocol::{Envelope, Event, MessagePayload, Request, Response, WireFormat};
use crate::{IpcError, Result};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, watch};
use tracing::{debug, info, warn};

/// Boxed future returned by request handlers.
pub type HandlerFuture = Pin<Box<dyn Future<Output = Response> + Send>>;

/// Trait implemented by services (`onyxd`, `onyx-compositor`) to handle IPC requests.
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

/// Multi-client Unix socket server.
pub struct IpcServer {
    socket_path: PathBuf,
    format: WireFormat,
    events_tx: broadcast::Sender<Event>,
    shutdown_tx: watch::Sender<bool>,
}

impl IpcServer {
    /// Creates a new IPC server bound to `socket_path`.
    pub fn new(socket_path: impl Into<PathBuf>, format: WireFormat) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let (shutdown_tx, _) = watch::channel(false);
        Self {
            socket_path: socket_path.into(),
            format,
            events_tx,
            shutdown_tx,
        }
    }

    /// Returns a clone of the broadcast sender for publishing events to clients.
    pub fn event_sender(&self) -> broadcast::Sender<Event> {
        self.events_tx.clone()
    }

    /// Broadcasts an [`Event`] to all subscribed clients.
    pub fn broadcast(&self, event: Event) {
        let _ = self.events_tx.send(event);
    }

    /// Triggers graceful shutdown of the accept loop and client tasks.
    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    /// Binds the Unix socket and serves incoming connections until shutdown.
    pub async fn run<H: RequestHandler>(&self, handler: Arc<H>) -> Result<()> {
        prepare_socket_path(&self.socket_path)?;
        let listener = UnixListener::bind(&self.socket_path)?;
        info!(path = %self.socket_path.display(), "IPC server listening");

        let mut shutdown_rx = self.shutdown_tx.subscribe();
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_ok() && *shutdown_rx.borrow() {
                        info!("IPC server shutting down");
                        break;
                    }
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((stream, _addr)) => {
                            let h = Arc::clone(&handler);
                            let ev_rx = self.events_tx.subscribe();
                            let sd_rx = self.shutdown_tx.subscribe();
                            let fmt = self.format;
                            tokio::spawn(async move {
                                handle_client(stream, h, ev_rx, sd_rx, fmt).await;
                            });
                        }
                        Err(err) => {
                            warn!(?err, "failed to accept IPC client");
                        }
                    }
                }
            }
        }

        let _ = std::fs::remove_file(&self.socket_path);
        Ok(())
    }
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

async fn handle_client<H: RequestHandler>(
    stream: UnixStream,
    handler: Arc<H>,
    mut events_rx: broadcast::Receiver<Event>,
    mut shutdown_rx: watch::Receiver<bool>,
    format: WireFormat,
) {
    let (mut reader, mut writer) = stream.into_split();
    let mut subscribed = false;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_ok() && *shutdown_rx.borrow() {
                    break;
                }
            }
            ev = events_rx.recv(), if subscribed => {
                match ev {
                    Ok(event) => {
                        let env = Envelope::event(event);
                        if write_frame(&mut writer, &env, format).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        debug!(skipped, "IPC client lagged behind broadcast events");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            frame_res = read_frame(&mut reader) => {
                match frame_res {
                    Ok(env) => {
                        if let MessagePayload::Request(req) = env.payload {
                            if matches!(req, Request::Subscribe) {
                                subscribed = true;
                                let resp = Envelope::response(env.correlation_id, Response::Subscribed);
                                if write_frame(&mut writer, &resp, format).await.is_err() {
                                    break;
                                }
                                continue;
                            }
                            let resp_payload = handler.handle(req).await;
                            let resp_env = Envelope::response(env.correlation_id, resp_payload);
                            if write_frame(&mut writer, &resp_env, format).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(IpcError::UnexpectedEof) => break,
                    Err(err) => {
                        debug!(?err, "IPC client read error");
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{ClientConfig, IpcClient};
    use crate::types::PerformanceProfile;
    use std::time::Duration;

    #[tokio::test]
    async fn server_client_rpc_and_broadcast() {
        let sock = std::env::temp_dir().join(format!("onyx-ipc-test-{}.sock", uuid::Uuid::new_v4()));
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
        let mut events = client.subscribe_events();
        tokio::time::sleep(Duration::from_millis(80)).await;

        let pong = client.request(Request::Ping).await.unwrap();
        assert_eq!(pong, Response::Pong { uptime_secs: 123 });

        server.broadcast(Event::ProfileChanged(PerformanceProfile::Gaming));
        let ev = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ev, Event::ProfileChanged(PerformanceProfile::Gaming));

        server.shutdown();
        let _ = handle.await;
    }
}
