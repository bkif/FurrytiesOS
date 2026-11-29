//! Nested Winit window backend for rapid development inside existing X11/Wayland sessions.

use crate::backend::OutputInfo;
use tracing::info;

/// Nested desktop window backend.
#[derive(Debug, Clone)]
pub struct WinitBackend {
    pub title: String,
    pub output: OutputInfo,
}

impl WinitBackend {
    pub fn new(width: u32, height: u32) -> Self {
        info!(width, height, "initialized Winit nested backend");
        Self {
            title: "FurrytiesOS Compositor (Nested)".into(),
            output: OutputInfo {
                name: "WINIT-1".into(),
                width,
                height,
                refresh_mhz: 60_000,
                scale: 1.0,
            },
        }
    }
}
