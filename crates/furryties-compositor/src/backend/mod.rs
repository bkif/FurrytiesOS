//! Display and input backends (DRM/KMS hardware, Winit nested window, Headless CI,
//! and multi-monitor `OutputManager`).

pub mod drm;
pub mod headless;
pub mod output_manager;
pub mod vt;
pub mod winit;

/// Selected compositor backend mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Drm,
    Winit,
    Headless,
}

/// Output geometry and refresh metadata.
#[derive(Debug, Clone)]
pub struct OutputInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub scale: f32,
}

impl Default for OutputInfo {
    fn default() -> Self {
        Self {
            name: "eDP-1".into(),
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
            scale: 1.0,
        }
    }
}
