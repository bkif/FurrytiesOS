//! Backdrop dim/blur modal overlay with spring entrance and `Esc` dismissal.

use crate::color::LiquidGlassMaterial;
use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, UiResponse, WidgetContext};

#[derive(Debug, Clone)]
pub struct ModalWidget {
    pub id: u64,
    pub open: bool,
    pub backdrop_alpha: Spring1D,
    pub dialog_scale: Spring1D,
}

impl ModalWidget {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            open: false,
            backdrop_alpha: Spring1D::new(0.0, SpringConfig::FLUID),
            dialog_scale: Spring1D::new(0.92, SpringConfig::SNAPPY),
        }
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.backdrop_alpha.set_target(if open { 0.55 } else { 0.0 });
        self.dialog_scale.set_target(if open { 1.0 } else { 0.92 });
    }

    pub fn on_escape(&mut self) -> UiResponse {
        if self.open {
            self.set_open(false);
            UiResponse {
                dismissed: true,
                ..Default::default()
            }
        } else {
            UiResponse::default()
        }
    }
}

impl StatefulWidget for ModalWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.backdrop_alpha.step(dt);
        self.dialog_scale.step(dt);
    }

    fn paint(&self, rect: Rect, _ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let a = self.backdrop_alpha.value.clamp(0.0, 1.0);
        if a <= 0.01 {
            return;
        }
        batch.push_quad(
            rect,
            CornerRadii::ZERO,
            ColorRGBA::new(0.0, 0.0, 0.0, a),
            0.0,
            z,
        );
        let s = self.dialog_scale.value;
        let dw = (rect.width * 0.45).min(520.0) * s;
        let dh = (rect.height * 0.40).min(360.0) * s;
        let dialog = Rect::new(
            rect.x + (rect.width - dw) * 0.5,
            rect.y + (rect.height - dh) * 0.5,
            dw,
            dh,
        );
        batch.push_glass(
            dialog,
            CornerRadii::CARD,
            LiquidGlassMaterial::OBSIDIAN.to_uniforms(),
            z + 1.0,
        );
    }
}
