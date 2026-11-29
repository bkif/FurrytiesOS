//! Parabolic & Gaussian dock icon magnification engine with continuous cursor
//! interpolation, neighbor displacement reflow, and bounce launch physics.

use furryties_ui::physics::{Spring1D, SpringConfig};

pub const MAX_MAGNIFICATION: f32 = 1.45;
pub const BASE_ICON_PX: f32 = 42.0;
pub const ICON_GAP_PX: f32 = 8.0;

/// Magnification falloff curve profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagnificationCurve {
    Parabolic,
    Gaussian,
}

/// Per-item spring kinematics driven by the magnification engine.
#[derive(Debug, Clone)]
pub struct IconMotion {
    pub scale: Spring1D,
    pub bounce_y: Spring1D,
    pub lift_y: f32,
    pub computed_x: f32,
    pub computed_size: f32,
}

impl IconMotion {
    pub fn new() -> Self {
        Self {
            scale: Spring1D::new(1.0, SpringConfig::SNAPPY),
            bounce_y: Spring1D::new(0.0, SpringConfig::SNAPPY),
            lift_y: 0.0,
            computed_x: 0.0,
            computed_size: BASE_ICON_PX,
        }
    }

    pub fn trigger_launch_bounce(&mut self) {
        self.bounce_y.velocity = -340.0;
        self.bounce_y.set_target(0.0);
    }
}

impl Default for IconMotion {
    fn default() -> Self {
        Self::new()
    }
}

/// Computes continuous magnification scales and horizontally reflowed icon slots.
#[derive(Debug, Clone)]
pub struct MagnificationEngine {
    pub curve: MagnificationCurve,
    pub max_scale: f32,
    pub radius_slots: f32,
    pub base_icon_px: f32,
    pub gap_px: f32,
    pub enabled: bool,
}

impl MagnificationEngine {
    pub fn new() -> Self {
        Self {
            curve: MagnificationCurve::Parabolic,
            max_scale: MAX_MAGNIFICATION,
            radius_slots: 2.2,
            base_icon_px: BASE_ICON_PX,
            gap_px: ICON_GAP_PX,
            enabled: true,
        }
    }

    /// Evaluates target scale for an item at slot distance `dist` from cursor.
    pub fn evaluate_scale(&self, dist: f32) -> f32 {
        if !self.enabled || dist.abs() >= self.radius_slots {
            return 1.0;
        }
        match self.curve {
            MagnificationCurve::Parabolic => {
                let norm = 1.0 - (dist.abs() / self.radius_slots);
                1.0 + (self.max_scale - 1.0) * norm * norm
            }
            MagnificationCurve::Gaussian => {
                let sigma = self.radius_slots * 0.45;
                let g = (-0.5 * (dist / sigma).powi(2)).exp();
                1.0 + (self.max_scale - 1.0) * g
            }
        }
    }

    /// Sets spring targets for `motions` using a discrete hovered index or continuous slot coordinate.
    pub fn apply_hover(&self, motions: &mut [IconMotion], hovered_slot: Option<f32>) {
        for (idx, motion) in motions.iter_mut().enumerate() {
            let target = match hovered_slot {
                Some(slot) => self.evaluate_scale(idx as f32 - slot),
                None => 1.0,
            };
            motion.scale.set_target(target);
        }
    }

    /// Advances all icon springs and reflows horizontal positions centered around `dock_center_x`.
    /// Returns the total rendered dock width in pixels.
    pub fn step_and_reflow(&self, motions: &mut [IconMotion], dock_center_x: f32, dt: f32) -> f32 {
        let count = motions.len();
        let mut total_width = 0.0f32;
        for (i, m) in motions.iter_mut().enumerate() {
            let s = m.scale.step(dt).clamp(0.85, self.max_scale + 0.1);
            let bounce = m.bounce_y.step(dt).clamp(-26.0, 4.0);
            m.computed_size = self.base_icon_px * s;
            m.lift_y = -(m.computed_size - self.base_icon_px) * 0.65 + bounce;
            total_width += m.computed_size;
            if i + 1 < count {
                total_width += self.gap_px;
            }
        }
        let mut cursor_x = dock_center_x - total_width * 0.5;
        for m in motions.iter_mut() {
            m.computed_x = cursor_x;
            cursor_x += m.computed_size + self.gap_px;
        }
        total_width
    }

    /// Converts a pointer X coordinate into a continuous slot index for smooth hover tracking.
    pub fn pointer_to_slot(&self, motions: &[IconMotion], pointer_x: f32) -> Option<f32> {
        if motions.is_empty() {
            return None;
        }
        let first = motions.first()?;
        let last = motions.last()?;
        let min_x = first.computed_x - self.gap_px;
        let max_x = last.computed_x + last.computed_size + self.gap_px;
        if pointer_x < min_x || pointer_x > max_x {
            return None;
        }
        for (i, m) in motions.iter().enumerate() {
            let center = m.computed_x + m.computed_size * 0.5;
            if pointer_x <= center {
                if i == 0 {
                    return Some(0.0);
                }
                let prev = &motions[i - 1];
                let prev_center = prev.computed_x + prev.computed_size * 0.5;
                let span = (center - prev_center).max(1.0);
                let frac = ((pointer_x - prev_center) / span).clamp(0.0, 1.0);
                return Some((i - 1) as f32 + frac);
            }
        }
        Some((motions.len() - 1) as f32)
    }
}

impl Default for MagnificationEngine {
    fn default() -> Self {
        Self::new()
    }
}
