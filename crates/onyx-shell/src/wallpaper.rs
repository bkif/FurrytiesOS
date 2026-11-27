//! Smooth cross-fade wallpaper surface controller.

use onyx_ui::physics::{Spring1D, SpringConfig};
use std::path::PathBuf;

/// Manages active and previous wallpaper paths with a spring-driven cross-fade.
#[derive(Debug, Clone)]
pub struct WallpaperSurface {
    pub current: Option<PathBuf>,
    pub previous: Option<PathBuf>,
    pub fade: Spring1D,
}

impl WallpaperSurface {
    pub fn new() -> Self {
        Self {
            current: None,
            previous: None,
            fade: Spring1D::new(1.0, SpringConfig::FLUID),
        }
    }

    pub fn transition_to(&mut self, path: PathBuf) {
        self.previous = self.current.take();
        self.current = Some(path);
        self.fade = Spring1D::new(0.0, SpringConfig::FLUID);
        self.fade.set_target(1.0);
    }

    pub fn step(&mut self, dt: f32) -> f32 {
        let alpha = self.fade.step(dt).clamp(0.0, 1.0);
        if self.fade.is_at_rest() {
            self.previous = None;
        }
        alpha
    }
}

impl Default for WallpaperSurface {
    fn default() -> Self {
        Self::new()
    }
}
