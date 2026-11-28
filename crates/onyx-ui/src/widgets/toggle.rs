//! Animated pill toggle switch with spring-interpolated thumb position.

use crate::color::lerp_oklab;
use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, UiResponse, WidgetContext};

#[derive(Debug, Clone)]
pub struct ToggleWidget {
    pub id: u64,
    pub checked: bool,
    pub thumb_progress: Spring1D,
}

impl ToggleWidget {
    pub fn new(id: u64, checked: bool) -> Self {
        Self {
            id,
            checked,
            thumb_progress: Spring1D::new(if checked { 1.0 } else { 0.0 }, SpringConfig::SNAPPY),
        }
    }

    pub fn toggle(&mut self) -> UiResponse {
        self.checked = !self.checked;
        self.thumb_progress.set_target(if self.checked { 1.0 } else { 0.0 });
        UiResponse {
            clicked: true,
            changed: true,
            ..Default::default()
        }
    }
}

impl StatefulWidget for ToggleWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.thumb_progress.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let t = self.thumb_progress.value.clamp(0.0, 1.0);
        let off_c = ColorRGBA::from_hex(&ctx.theme.outline, 0.55);
        let on_c = ColorRGBA::from_hex(&ctx.theme.primary, 1.0);
        let track_color = lerp_oklab(off_c, on_c, t);
        batch.push_quad(rect, CornerRadii::PILL, track_color, 0.0, z);

        let thumb_d = (rect.height - 6.0).max(8.0);
        let travel = (rect.width - thumb_d - 6.0).max(0.0);
        let thumb_rect = Rect::new(rect.x + 3.0 + travel * t, rect.y + 3.0, thumb_d, thumb_d);
        batch.push_quad(thumb_rect, CornerRadii::PILL, ColorRGBA::WHITE, 0.0, z + 0.1);
    }
}
