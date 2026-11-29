//! Linear and circular ring progress gauges with smooth spring fill.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressMode {
    Linear,
    CircularRing,
}

#[derive(Debug, Clone)]
pub struct ProgressWidget {
    pub id: u64,
    pub mode: ProgressMode,
    pub progress: Spring1D,
}

impl ProgressWidget {
    pub fn new(id: u64, mode: ProgressMode, initial: f32) -> Self {
        Self {
            id,
            mode,
            progress: Spring1D::new(initial.clamp(0.0, 1.0), SpringConfig::FLUID),
        }
    }

    pub fn set_progress(&mut self, value: f32) {
        self.progress.set_target(value.clamp(0.0, 1.0));
    }

    /// Generates arc polyline vertices for `CircularRing` mode.
    pub fn sample_ring_arc(&self, center: Vec2, radius: f32, segments: usize) -> Vec<Vec2> {
        let frac = self.progress.value.clamp(0.0, 1.0);
        let count = ((segments as f32 * frac).ceil() as usize).max(1);
        let start_angle = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * frac;
        (0..=count)
            .map(|i| {
                let t = i as f32 / count as f32;
                let a = start_angle + sweep * t;
                Vec2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect()
    }
}

impl StatefulWidget for ProgressWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.progress.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let frac = self.progress.value.clamp(0.0, 1.0);
        batch.push_quad(
            rect,
            CornerRadii::PILL,
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.72),
            0.0,
            z,
        );
        batch.push_quad(
            Rect::new(rect.x, rect.y, rect.width * frac, rect.height),
            CornerRadii::PILL,
            ColorRGBA::from_hex(&ctx.theme.primary, 1.0),
            0.0,
            z + 0.1,
        );
    }
}
