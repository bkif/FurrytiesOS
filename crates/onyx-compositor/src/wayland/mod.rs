//! Wayland protocol managers (`xdg_shell`, `wlr-layer-shell`, `XWayland`,
//! `ext-session-lock-v1`, clipboard broker, drag-and-drop, and `zwlr_screencopy`).

pub mod clipboard;
pub mod dnd;
pub mod layer_shell;
pub mod screencopy;
pub mod session_lock;
pub mod xdg;
pub mod xwayland;
