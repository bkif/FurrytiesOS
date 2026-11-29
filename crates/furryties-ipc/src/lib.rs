//! FurrytiesOS Inter-Process Communication (IPC) Library.
//!
//! Provides a versioned, length-prefixed framing protocol over Unix domain
//! sockets (`/run/furrytiesd.sock` and `$XDG_RUNTIME_DIR/furryties.sock`) supporting both
//! JSON and Bincode wire encodings, optional CRC32 integrity verification,
//! fast LZ-RLE payload compression, incremental zero-copy streaming decoding,
//! per-peer `SO_PEERCRED` authorization, token-bucket rate limiting, and
//! auto-reconnecting pipelined clients with topic-filtered event subscriptions.

pub mod app_types;
pub mod batch;
pub mod client;
pub mod codec;
pub mod compositor_types;
pub mod metrics_types;
pub mod peer;
pub mod protocol;
pub mod rate_limit;
pub mod reconnect;
pub mod router;
pub mod server;
pub mod subscription;
pub mod theme_types;
pub mod transport;
pub mod types;

use std::path::PathBuf;
use thiserror::Error;

/// Default system daemon socket path.
pub const DEFAULT_DAEMON_SOCKET: &str = "/run/furrytiesd.sock";

/// Fallback user-session daemon socket filename under `$XDG_RUNTIME_DIR`.
pub const USER_DAEMON_SOCKET_NAME: &str = "furrytiesd.sock";

/// Default compositor socket filename under `$XDG_RUNTIME_DIR`.
pub const COMPOSITOR_SOCKET_NAME: &str = "furryties.sock";

/// Current IPC wire protocol version.
pub const PROTOCOL_VERSION: u16 = 1;

/// Maximum allowed frame payload size (16 MiB) to guard against OOM attacks.
pub const MAX_FRAME_SIZE: usize = 16 * 1024 * 1024;

/// Unified error type for `furryties-ipc`.
#[derive(Debug, Error)]
pub enum IpcError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Bincode serialization error: {0}")]
    Bincode(#[from] bincode::Error),

    #[error("frame exceeds maximum allowed size ({size} > {max} bytes)")]
    FrameTooLarge { size: usize, max: usize },

    #[error("unexpected end of stream while reading frame")]
    UnexpectedEof,

    #[error("unsupported protocol version {found} (expected {expected})")]
    UnsupportedVersion { found: u16, expected: u16 },

    #[error("CRC32 checksum mismatch (expected 0x{expected:08x}, computed 0x{actual:08x})")]
    ChecksumMismatch { expected: u32, actual: u32 },

    #[error("payload compression/decompression failed: {0}")]
    CompressionError(String),

    #[error("corrupted wire frame: {0}")]
    FrameCorrupted(String),

    #[error("remote server returned error: {0}")]
    RemoteError(String),

    #[error("client is not connected")]
    NotConnected,

    #[error("request timed out after {0} ms")]
    Timeout(u64),

    #[error("channel closed")]
    ChannelClosed,

    #[error("client exceeded IPC rate limit; retry after {retry_after_ms} ms")]
    RateLimited { retry_after_ms: u64 },

    #[error("peer uid {uid} is not authorized for operation '{method}'")]
    UnauthorizedPeer { uid: u32, method: String },

    #[error("server is shutting down and draining active connections")]
    ShutdownInProgress,
}

/// Result alias for `furryties-ipc`.
pub type Result<T> = std::result::Result<T, IpcError>;

/// Resolves the daemon socket path, checking `FURRYTIES_DAEMON_SOCK`, `/run/furrytiesd.sock`,
/// and falling back to `$XDG_RUNTIME_DIR/furrytiesd.sock` or `/tmp/furrytiesd.sock`.
pub fn resolve_daemon_socket_path() -> PathBuf {
    if let Ok(path) = std::env::var("FURRYTIES_DAEMON_SOCK") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    let system_path = PathBuf::from(DEFAULT_DAEMON_SOCKET);
    if system_path.exists() {
        return system_path;
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            return PathBuf::from(runtime_dir).join(USER_DAEMON_SOCKET_NAME);
        }
    }
    PathBuf::from("/tmp").join(USER_DAEMON_SOCKET_NAME)
}

/// Resolves the compositor socket path, checking `FURRYTIES_COMPOSITOR_SOCK` and
/// `$XDG_RUNTIME_DIR/furryties.sock`.
pub fn resolve_compositor_socket_path() -> PathBuf {
    if let Ok(path) = std::env::var("FURRYTIES_COMPOSITOR_SOCK") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            return PathBuf::from(runtime_dir).join(COMPOSITOR_SOCKET_NAME);
        }
    }
    PathBuf::from("/tmp").join(COMPOSITOR_SOCKET_NAME)
}
