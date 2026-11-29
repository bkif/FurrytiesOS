//! `zwp_pointer_constraints_v1` & `zwp_relative_pointer_v1` pointer lock,
//! confinement, and pointer acceleration profile engine for low-latency Gaming
//! and precision desktop workflows.

use furryties_ui::math::{Rect, Vec2};
use serde::{Deserialize, Serialize};

/// Pointer acceleration curve matching `libinput` profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PointerAccelProfile {
    /// 1:1 raw unaccelerated mouse input (enabled automatically in Gaming mode).
    Flat,
    /// Velocity-dependent adaptive acceleration curve for desktop pointing.
    #[default]
    Adaptive,
}

/// Active Wayland pointer constraint mode bound to a focused client window.
#[derive(Debug, Clone, PartialEq)]
pub enum PointerConstraint {
    /// Cursor position is frozen; client receives unaccelerated relative deltas.
    Locked {
        window_id: u64,
        hint_pos: Option<Vec2>,
    },
    /// Cursor stays clamped inside `region` in global logical coordinates.
    Confined {
        window_id: u64,
        region: Rect,
    },
}

/// Manages global cursor coordinates, acceleration curves, and Wayland pointer constraints.
#[derive(Debug, Clone)]
pub struct PointerState {
    pub position: Vec2,
    pub accel_profile: PointerAccelProfile,
    /// Pointer speed factor in `-1.0..=1.0` (0.0 = default).
    pub accel_speed: f32,
    pub constraint: Option<PointerConstraint>,
    pub visible: bool,
}

impl Default for PointerState {
    fn default() -> Self {
        Self {
            position: Vec2::new(960.0, 540.0),
            accel_profile: PointerAccelProfile::Adaptive,
            accel_speed: 0.0,
            constraint: None,
            visible: true,
        }
    }
}

impl PointerState {
    pub fn lock_to_window(&mut self, window_id: u64, hint: Option<Vec2>) {
        self.constraint = Some(PointerConstraint::Locked {
            window_id,
            hint_pos: hint,
        });
        self.visible = false;
    }

    pub fn confine_to_region(&mut self, window_id: u64, region: Rect) {
        self.constraint = Some(PointerConstraint::Confined { window_id, region });
        self.position.x = self
            .position
            .x
            .clamp(region.x, region.x + region.width.max(1.0));
        self.position.y = self
            .position
            .y
            .clamp(region.y, region.y + region.height.max(1.0));
    }

    pub fn clear_constraint_for_window(&mut self, window_id: u64) {
        let matches = match &self.constraint {
            Some(PointerConstraint::Locked { window_id: id, .. })
            | Some(PointerConstraint::Confined { window_id: id, .. }) => *id == window_id,
            None => false,
        };
        if matches {
            if let Some(PointerConstraint::Locked {
                hint_pos: Some(hint),
                ..
            }) = self.constraint
            {
                self.position = hint;
            }
            self.constraint = None;
            self.visible = true;
        }
    }

    /// Processes a raw hardware pointer motion `(dx_unaccel, dy_unaccel)` over `dt` seconds.
    /// Returns `(accelerated_delta, unaccelerated_delta)` for `zwp_relative_pointer_v1`.
    pub fn apply_relative_motion(
        &mut self,
        dx_unaccel: f32,
        dy_unaccel: f32,
        dt: f32,
        desktop_bounds: Rect,
    ) -> (Vec2, Vec2) {
        let raw = Vec2::new(dx_unaccel, dy_unaccel);
        let gain = self.compute_accel_gain(raw.length(), dt);
        let accel = Vec2::new(raw.x * gain, raw.y * gain);

        match &self.constraint {
            Some(PointerConstraint::Locked { .. }) => {
                // Position stays frozen; client consumes relative deltas directly.
            }
            Some(PointerConstraint::Confined { region, .. }) => {
                self.position.x = (self.position.x + accel.x)
                    .clamp(region.x, (region.x + region.width - 1.0).max(region.x));
                self.position.y = (self.position.y + accel.y)
                    .clamp(region.y, (region.y + region.height - 1.0).max(region.y));
            }
            None => {
                self.position.x = (self.position.x + accel.x).clamp(
                    desktop_bounds.x,
                    (desktop_bounds.x + desktop_bounds.width - 1.0).max(desktop_bounds.x),
                );
                self.position.y = (self.position.y + accel.y).clamp(
                    desktop_bounds.y,
                    (desktop_bounds.y + desktop_bounds.height - 1.0).max(desktop_bounds.y),
                );
            }
        }

        (accel, raw)
    }

    fn compute_accel_gain(&self, distance: f32, dt: f32) -> f32 {
        let base_scale = (1.0 + self.accel_speed.clamp(-1.0, 1.0) * 0.65).max(0.25);
        match self.accel_profile {
            PointerAccelProfile::Flat => base_scale,
            PointerAccelProfile::Adaptive => {
                let speed = distance / dt.max(0.001);
                // Smooth piecewise libinput-inspired acceleration ramp.
                let curve = if speed < 150.0 {
                    0.85
                } else if speed < 900.0 {
                    0.85 + ((speed - 150.0) / 750.0) * 1.15
                } else {
                    2.0
                };
                base_scale * curve
            }
        }
    }
}
