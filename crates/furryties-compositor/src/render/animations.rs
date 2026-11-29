//! Compositor spring animation coordinator for workspace slide transitions,
//! window map/unmap scale+fade transitions, and reduced-motion accessibility.

use furryties_ui::physics::{Spring1D, SpringConfig};
use std::collections::HashMap;

/// Active map/unmap lifecycle animation for a single window.
#[derive(Debug, Clone)]
pub struct WindowTransition {
    pub window_id: u64,
    pub opacity: Spring1D,
    pub scale: Spring1D,
    pub closing: bool,
}

impl WindowTransition {
    pub fn opening(window_id: u64) -> Self {
        let mut opacity = Spring1D::new(0.0, SpringConfig::SNAPPY);
        opacity.set_target(1.0);
        let mut scale = Spring1D::new(0.92, SpringConfig::FLUID);
        scale.set_target(1.0);
        Self {
            window_id,
            opacity,
            scale,
            closing: false,
        }
    }

    pub fn start_close(&mut self) {
        self.closing = true;
        self.opacity.set_target(0.0);
        self.scale.set_target(0.90);
    }

    pub fn is_finished_closing(&self) -> bool {
        self.closing && self.opacity.value <= 0.03
    }
}

/// Coordinates all compositor-level spring animations across workspaces and windows.
#[derive(Debug, Clone)]
pub struct CompositorAnimator {
    pub reduced_motion: bool,
    /// Horizontal normalized workspace offset (`0.0` at rest; `-1.0..1.0` during slide).
    pub workspace_slide_x: Spring1D,
    /// Overview zoom progress (`0.0` normal, `1.0` zoomed out).
    pub overview_zoom: Spring1D,
    window_anims: HashMap<u64, WindowTransition>,
}

impl Default for CompositorAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl CompositorAnimator {
    pub fn new() -> Self {
        Self {
            reduced_motion: false,
            workspace_slide_x: Spring1D::new(0.0, SpringConfig::FLUID),
            overview_zoom: Spring1D::new(0.0, SpringConfig::FLUID),
            window_anims: HashMap::new(),
        }
    }

    pub fn on_workspace_switch(&mut self, from_ws: u8, to_ws: u8) {
        if self.reduced_motion || from_ws == to_ws {
            self.workspace_slide_x.value = 0.0;
            self.workspace_slide_x.target = 0.0;
            return;
        }
        let dir = if to_ws > from_ws { 1.0 } else { -1.0 };
        self.workspace_slide_x.value = dir;
        self.workspace_slide_x.set_target(0.0);
    }

    pub fn on_window_mapped(&mut self, window_id: u64) {
        let mut tr = WindowTransition::opening(window_id);
        if self.reduced_motion {
            tr.opacity.value = 1.0;
            tr.scale.value = 1.0;
        }
        self.window_anims.insert(window_id, tr);
    }

    pub fn on_window_closing(&mut self, window_id: u64) {
        if self.reduced_motion {
            self.window_anims.remove(&window_id);
            return;
        }
        if let Some(tr) = self.window_anims.get_mut(&window_id) {
            tr.start_close();
        }
    }

    pub fn window_opacity(&self, window_id: u64) -> f32 {
        self.window_anims
            .get(&window_id)
            .map(|t| t.opacity.value.clamp(0.0, 1.0))
            .unwrap_or(1.0)
    }

    pub fn window_scale(&self, window_id: u64) -> f32 {
        self.window_anims
            .get(&window_id)
            .map(|t| t.scale.value.clamp(0.5, 1.25))
            .unwrap_or(1.0)
    }

    /// Advances all compositor springs by `dt` seconds and returns IDs of windows
    /// whose close transitions have completed.
    pub fn step(&mut self, dt: f32) -> Vec<u64> {
        self.workspace_slide_x.step(dt);
        self.overview_zoom.step(dt);

        let mut finished_closed = Vec::new();
        for (&id, tr) in &mut self.window_anims {
            tr.opacity.step(dt);
            tr.scale.step(dt);
            if tr.is_finished_closing() {
                finished_closed.push(id);
            }
        }
        for id in &finished_closed {
            self.window_anims.remove(id);
        }
        finished_closed
    }

    pub fn has_active_animations(&self) -> bool {
        !self.workspace_slide_x.is_at_rest()
            || !self.overview_zoom.is_at_rest()
            || self
                .window_anims
                .values()
                .any(|t| !t.opacity.is_at_rest() || !t.scale.is_at_rest())
    }
}
