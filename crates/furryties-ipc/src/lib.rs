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

/// Alternate system runtime directory socket path created by systemd `RuntimeDirectory=furryties`.
pub const SYSTEM_DAEMON_RUNTIME_SOCKET: &str = "/run/furryties/furrytiesd.sock";

/// Alternate system runtime directory compositor socket path.
pub const SYSTEM_COMPOSITOR_RUNTIME_SOCKET: &str = "/run/furryties/furryties.sock";

fn push_unique_path(list: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !candidate.as_os_str().is_empty() && !list.iter().any(|p| p == &candidate) {
        list.push(candidate);
    }
}

fn scan_run_user_sockets(socket_filename: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/run/user") {
        let mut uid_dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        uid_dirs.sort();
        for dir in uid_dirs {
            let sock = dir.join(socket_filename);
            if sock.exists() {
                found.push(sock);
            }
        }
    }
    found
}

/// Returns ordered candidate Unix socket paths for `furrytiesd`, covering root/tty2
/// invocations where `XDG_RUNTIME_DIR` is unset or points to `/run/user/0`.
pub fn daemon_socket_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(path) = std::env::var("FURRYTIES_DAEMON_SOCK") {
        if !path.is_empty() {
            push_unique_path(&mut out, PathBuf::from(path));
        }
    }
    push_unique_path(&mut out, PathBuf::from(DEFAULT_DAEMON_SOCKET));
    push_unique_path(&mut out, PathBuf::from(SYSTEM_DAEMON_RUNTIME_SOCKET));
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            push_unique_path(&mut out, PathBuf::from(runtime_dir).join(USER_DAEMON_SOCKET_NAME));
        }
    }
    push_unique_path(
        &mut out,
        PathBuf::from("/run/user/1000").join(USER_DAEMON_SOCKET_NAME),
    );
    for sock in scan_run_user_sockets(USER_DAEMON_SOCKET_NAME) {
        push_unique_path(&mut out, sock);
    }
    push_unique_path(&mut out, PathBuf::from("/tmp").join(USER_DAEMON_SOCKET_NAME));
    out
}

/// Returns ordered candidate Unix socket paths for `furryties-compositor`, covering
/// cross-TTY and `root` / `sudo` invocations (`tty2`, systemd services, etc.).
pub fn compositor_socket_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(path) = std::env::var("FURRYTIES_COMPOSITOR_SOCK") {
        if !path.is_empty() {
            push_unique_path(&mut out, PathBuf::from(path));
        }
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            push_unique_path(&mut out, PathBuf::from(runtime_dir).join(COMPOSITOR_SOCKET_NAME));
        }
    }
    push_unique_path(
        &mut out,
        PathBuf::from("/run/user/1000").join(COMPOSITOR_SOCKET_NAME),
    );
    for sock in scan_run_user_sockets(COMPOSITOR_SOCKET_NAME) {
        push_unique_path(&mut out, sock);
    }
    push_unique_path(&mut out, PathBuf::from(SYSTEM_COMPOSITOR_RUNTIME_SOCKET));
    push_unique_path(&mut out, PathBuf::from("/tmp").join(COMPOSITOR_SOCKET_NAME));
    out
}

/// Resolves the daemon socket path, checking `FURRYTIES_DAEMON_SOCK`, `/run/furrytiesd.sock`,
/// `/run/furryties/furrytiesd.sock`, `$XDG_RUNTIME_DIR/furrytiesd.sock`, `/run/user/1000/furrytiesd.sock`,
/// any active `/run/user/*/furrytiesd.sock`, and falling back to `/tmp/furrytiesd.sock`.
pub fn resolve_daemon_socket_path() -> PathBuf {
    if let Ok(path) = std::env::var("FURRYTIES_DAEMON_SOCK") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Some(candidate) = resolve_first_existing_socket(&daemon_socket_candidates()) {
        return candidate;
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            return PathBuf::from(runtime_dir).join(USER_DAEMON_SOCKET_NAME);
        }
    }
    if PathBuf::from("/run/furryties").is_dir() {
        return PathBuf::from(SYSTEM_DAEMON_RUNTIME_SOCKET);
    }
    PathBuf::from("/tmp").join(USER_DAEMON_SOCKET_NAME)
}

/// Resolves the compositor socket path, checking `FURRYTIES_COMPOSITOR_SOCK`,
/// `$XDG_RUNTIME_DIR/furryties.sock`, `/run/user/1000/furryties.sock`, active `/run/user/*/furryties.sock`,
/// `/run/furryties/furryties.sock`, and falling back to `/tmp/furryties.sock`.
pub fn resolve_compositor_socket_path() -> PathBuf {
    if let Ok(path) = std::env::var("FURRYTIES_COMPOSITOR_SOCK") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Some(candidate) = resolve_first_existing_socket(&compositor_socket_candidates()) {
        return candidate;
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            return PathBuf::from(runtime_dir).join(COMPOSITOR_SOCKET_NAME);
        }
    }
    PathBuf::from("/tmp").join(COMPOSITOR_SOCKET_NAME)
}

/// Returns the first existing socket path from `candidates`, if any.
pub fn resolve_first_existing_socket(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.exists()).cloned()
}

#[cfg(test)]
mod socket_resolution_tests {
    use super::*;

    #[test]
    fn daemon_and_compositor_candidates_cover_root_and_user_runtime_dirs() {
        let daemon_paths = daemon_socket_candidates();
        assert!(daemon_paths.contains(&PathBuf::from(DEFAULT_DAEMON_SOCKET)));
        assert!(daemon_paths.contains(&PathBuf::from(SYSTEM_DAEMON_RUNTIME_SOCKET)));
        assert!(daemon_paths.contains(&PathBuf::from("/run/user/1000/furrytiesd.sock")));

        let comp_paths = compositor_socket_candidates();
        assert!(comp_paths.contains(&PathBuf::from("/run/user/1000/furryties.sock")));
        assert!(comp_paths.contains(&PathBuf::from(SYSTEM_COMPOSITOR_RUNTIME_SOCKET)));
    }

    #[test]
    fn root_without_xdg_runtime_dir_resolves_first_existing_candidate_socket() {
        let dir = std::env::temp_dir().join(format!(
            "furryties-ipc-sock-probe-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let missing_primary = dir.join("missing-furrytiesd.sock");
        let user_1000_fallback = dir.join("user-1000-furrytiesd.sock");
        std::fs::write(&user_1000_fallback, b"").unwrap();

        let resolved = resolve_first_existing_socket(&[
            missing_primary,
            user_1000_fallback.clone(),
            dir.join("system-furrytiesd.sock"),
        ]);
        assert_eq!(resolved.as_deref(), Some(user_1000_fallback.as_path()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
