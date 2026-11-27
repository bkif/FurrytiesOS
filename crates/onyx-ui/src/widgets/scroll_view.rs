//! Inertial kinetic scrolling container with auto-hiding glass scrollbar.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

#[derive(Debug, Clone)]
pub struct ScrollViewWidget {
    pub id: u64,
    pub offset_y: f32,
    pub velocity_y: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub scrollbar_opacity: Spring1D,
}

impl ScrollViewWidget {
    pub fn new(id: u64, viewport_height: f32, content_height: f32) -> Self {
        Self {
            id,
            offset_y: 0.0,
            velocity_y: 0.0,
            content_height,
            viewport_height,
            scrollbar_opacity: Spring1D::new(0.0, SpringConfig::FLUID),
        }
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.viewport_height).max(0.0)
    }

    pub fn apply_wheel_delta(&mut self, delta_y: f32) {
        self.velocity_y += delta_y * 10.0;
        self.scrollbar_opacity.set_target(0.85);
    }

    pub fn thumb_rect(&self, viewport: Rect) -> Option<Rect> {
        let max_s = self.max_scroll();
        if max_s <= 0.0 || self.content_height <= 0.0 {
            return None;
        }
        let ratio = (viewport.height / self.content_height).clamp(0.1, 1.0);
        let thumb_h = (viewport.height * ratio).max(24.0);
        let frac = (self.offset_y / max_s).clamp(0.0, 1.0);
        let y = viewport.y + (viewport.height - thumb_h) * frac;
        Some(Rect::new(viewport.x + viewport.width - 8.0, y, 5.0, thumb_h))
    }
}

impl StatefulWidget for ScrollViewWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        if self.velocity_y.abs() > 0.5 {
            self.offset_y = (self.offset_y + self.velocity_y * dt).clamp(0.0, self.max_scroll());
            let friction = (-8.0 * dt).exp();
            self.velocity_y *= friction;
        } else {
            self.velocity_y = 0.0;
            self.scrollbar_opacity.set_target(0.0);
        }
        self.scrollbar_opacity.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let alpha = self.scrollbar_opacity.value.clamp(0.0, 1.0);
        if alpha > 0.01 {
            if let Some(thumb) = self.thumb_rect(rect) {
                batch.push_quad(
                    thumb,
                    CornerRadii::PILL,
                    ColorRGBA::from_hex(&ctx.theme.on_surface_variant, alpha * 0.6),
                    0.0,
                    z + 0.2,
                );
            }
        }
    }
}
