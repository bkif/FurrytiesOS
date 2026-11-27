//! XWayland bridge for legacy X11 applications (e.g. Steam, Proton games).

use tracing::info;

/// Tracks the XWayland server display and readiness state.
#[derive(Debug, Clone)]
pub struct XWaylandBridge {
    pub display_number: u32,
    pub active: bool,
}

impl XWaylandBridge {
    pub fn new(display_number: u32) -> Self {
        Self {
            display_number,
            active: false,
        }
    }

    pub fn display_env(&self) -> String {
        format!(":{}", self.display_number)
    }

    pub fn mark_ready(&mut self) {
        self.active = true;
        info!(display = %self.display_env(), "XWayland bridge ready");
    }
}
