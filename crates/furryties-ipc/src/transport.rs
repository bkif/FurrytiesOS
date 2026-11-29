//! Transport helpers: in-memory duplex IPC channels for deterministic zero-syscall
//! testing, multi-connection client pools, and socket endpoint discovery.

use crate::client::{ClientConfig, IpcClient};
use crate::codec::{write_frame_with_options, FrameDecoder, FrameOptions};
use crate::protocol::{Envelope, MessagePayload, Request, Response, WireFormat};
use crate::server::RequestHandler;
use crate::{IpcError, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{duplex, DuplexStream};

/// Bi-directional in-memory IPC channel backed by `tokio::io::duplex`,
/// enabling deterministic framing and RPC tests without touching the filesystem.
pub struct MemoryTransport {
    stream: DuplexStream,
    decoder: FrameDecoder,
    options: FrameOptions,
}

impl MemoryTransport {
    /// Creates a connected pair of in-memory IPC endpoints (`client_end`, `server_end`).
    pub fn pair(buffer_size: usize, options: FrameOptions) -> (Self, Self) {
        let (a, b) = duplex(buffer_size.max(1024));
        (
            Self {
                stream: a,
                decoder: FrameDecoder::new(),
                options,
            },
            Self {
                stream: b,
                decoder: FrameDecoder::new(),
                options,
            },
        )
    }

    pub async fn send(&mut self, env: &Envelope) -> Result<usize> {
        write_frame_with_options(&mut self.stream, env, self.options).await
    }

    pub async fn recv(&mut self) -> Result<Envelope> {
        self.decoder.read_next(&mut self.stream).await
    }

    /// Serves requests on this endpoint until the peer closes the channel.
    pub async fn serve_requests<H: RequestHandler>(mut self, handler: Arc<H>) -> Result<u64> {
        let mut handled = 0u64;
        loop {
            match self.recv().await {
                Ok(env) => {
                    if let MessagePayload::Request(req) = env.payload {
                        let resp = handler.handle(req).await;
                        let reply = Envelope::response(env.correlation_id, resp);
                        self.send(&reply).await?;
                        handled += 1;
                    }
                }
                Err(IpcError::UnexpectedEof) => break,
                Err(err) => return Err(err),
            }
        }
        Ok(handled)
    }
}

/// Round-robin pool of [`IpcClient`] connections for high-throughput CLI/daemon consumers.
#[derive(Clone)]
pub struct ClientPool {
    clients: Arc<Vec<IpcClient>>,
    cursor: Arc<AtomicUsize>,
}

impl ClientPool {
    /// Creates a pool of `pool_size` managed [`IpcClient`] instances targeting `config`.
    pub fn connect(config: ClientConfig, pool_size: usize) -> Self {
        let count = pool_size.clamp(1, 32);
        let mut clients = Vec::with_capacity(count);
        for _ in 0..count {
            let mut c = config.clone();
            // Only the first client in the pool needs broadcast subscription by default.
            if !clients.is_empty() {
                c.auto_subscribe = false;
                c.subscribed_topics.clear();
            }
            clients.push(IpcClient::connect(c));
        }
        Self {
            clients: Arc::new(clients),
            cursor: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn len(&self) -> usize {
        self.clients.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clients.is_empty()
    }

    /// Selects the next client in round-robin order and dispatches `req`.
    pub async fn request(&self, req: Request) -> Result<Response> {
        let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % self.clients.len();
        self.clients[idx].request(req).await
    }

    /// Waits for all pooled clients to connect within `timeout`.
    pub async fn wait_all_connected(&self, timeout: std::time::Duration) -> Result<()> {
        for client in self.clients.iter() {
            client.wait_connected(timeout).await?;
        }
        Ok(())
    }

    /// Shuts down all connections in the pool.
    pub async fn shutdown(&self) {
        for client in self.clients.iter() {
            client.shutdown().await;
        }
    }
}

/// Endpoint discovery descriptor returned by [`discover_endpoints`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredEndpoints {
    pub daemon_socket: PathBuf,
    pub daemon_reachable: bool,
    pub compositor_socket: PathBuf,
    pub compositor_reachable: bool,
    pub preferred_format: WireFormat,
}

/// Inspects the runtime filesystem to locate live `furrytiesd` and `furryties-compositor` sockets.
pub fn discover_endpoints() -> DiscoveredEndpoints {
    let daemon_socket = crate::resolve_daemon_socket_path();
    let compositor_socket = crate::resolve_compositor_socket_path();
    let daemon_reachable = is_unix_socket(&daemon_socket);
    let compositor_reachable = is_unix_socket(&compositor_socket);
    let preferred_format = match std::env::var("FURRYTIES_IPC_FORMAT")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "bincode" | "bin" => WireFormat::Bincode,
        _ => WireFormat::Json,
    };

    DiscoveredEndpoints {
        daemon_socket,
        daemon_reachable,
        compositor_socket,
        compositor_reachable,
        preferred_format,
    }
}

#[cfg(unix)]
fn is_unix_socket(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::metadata(path)
        .map(|m| m.file_type().is_socket())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_unix_socket(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_transport_serves_multiple_frames() {
        let opts = FrameOptions::hardened(WireFormat::Bincode);
        let (mut client_end, server_end) = MemoryTransport::pair(8192, opts);

        let handler = Arc::new(|req: Request| async move {
            match req {
                Request::Ping => Response::Pong { uptime_secs: 42 },
                _ => Response::Ok,
            }
        });

        let srv = tokio::spawn(async move { server_end.serve_requests(handler).await.unwrap() });

        for id in 1..=10 {
            client_end
                .send(&Envelope::request(id, Request::Ping))
                .await
                .unwrap();
            let reply = client_end.recv().await.unwrap();
            assert_eq!(reply.correlation_id, id);
            assert_eq!(
                reply.payload,
                MessagePayload::Response(Response::Pong { uptime_secs: 42 })
            );
        }

        drop(client_end);
        let handled = srv.await.unwrap();
        assert_eq!(handled, 10);
    }
}
