//! Spring-tracked horizontal/vertical slider widget with tick marks and value snapping.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, UiResponse, WidgetContext};

#[derive(Debug, Clone)]
pub struct SliderWidget {
    pub id: u64,
    pub min: f32,
    pub max: f32,
    pub value: f32,
    pub step: Option<f32>,
    pub vertical: bool,
    pub visual_fraction: Spring1D,
}

impl SliderWidget {
    pub fn new(id: u64, min: f32, max: f32, initial: f32) -> Self {
        let clamped = initial.clamp(min, max);
        let frac = ((clamped - min) / (max - min).max(1e-5)).clamp(0.0, 1.0);
        Self {
            id,
            min,
            max,
            value: clamped,
            step: None,
            vertical: false,
            visual_fraction: Spring1D::new(frac, SpringConfig::SNAPPY),
        }
    }

    pub fn set_from_pointer(&mut self, rect: Rect, point: Vec2) -> UiResponse {
        let raw_frac = if self.vertical {
            1.0 - ((point.y - rect.y) / rect.height.max(1.0))
        } else {
            (point.x - rect.x) / rect.width.max(1.0)
        }
        .clamp(0.0, 1.0);

        let mut next = self.min + raw_frac * (self.max - self.min);
        if let Some(step) = self.step {
            if step > 0.0 {
                next = (next / step).round() * step;
            }
        }
        next = next.clamp(self.min, self.max);
        let changed = (next - self.value).abs() > 1e-5;
        self.value = next;
        let norm = ((next - self.min) / (self.max - self.min).max(1e-5)).clamp(0.0, 1.0);
        self.visual_fraction.set_target(norm);
        UiResponse {
            changed,
            ..Default::default()
        }
    }
}

impl StatefulWidget for SliderWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.visual_fraction.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let frac = self.visual_fraction.value.clamp(0.0, 1.0);
        let track = Rect::new(rect.x, rect.y + rect.height * 0.5 - 3.0, rect.width, 6.0);
        batch.push_quad(
            track,
            CornerRadii::PILL,
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.8),
            0.0,
            z,
        );
        batch.push_quad(
            Rect::new(track.x, track.y, track.width * frac, track.height),
            CornerRadii::PILL,
            ColorRGBA::from_hex(&ctx.theme.primary, 1.0),
            0.0,
            z + 0.1,
        );
    }
}
