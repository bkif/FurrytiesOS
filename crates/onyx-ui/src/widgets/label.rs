//! Styled text label widget supporting wrapping, monospace telemetry mode, and ellipsis.

use crate::math::{ColorRGBA, Rect};
use crate::renderer::batch::GpuDrawBatch;
use crate::text_engine::{ShapedText, TextShaper};
use crate::widgets::{StatefulWidget, WidgetContext};

#[derive(Debug, Clone)]
pub struct LabelWidget {
    pub id: u64,
    pub text: String,
    pub font_size: f32,
    pub monospace: bool,
    pub max_lines: Option<usize>,
    pub color: Option<ColorRGBA>,
}

impl LabelWidget {
    pub fn new(id: u64, text: impl Into<String>, font_size: f32) -> Self {
        Self {
            id,
            text: text.into(),
            font_size,
            monospace: false,
            max_lines: None,
            color: None,
        }
    }

    pub fn shape(&self, max_width: f32) -> ShapedText {
        let mut shaper = TextShaper::new(self.font_size);
        if self.monospace {
            shaper.char_advance_ratio = 0.60;
        }
        shaper.shape(&self.text, max_width, self.max_lines)
    }
}

impl StatefulWidget for LabelWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let _shaped = self.shape(rect.width);
        let color = self
            .color
            .unwrap_or_else(|| ColorRGBA::from_hex(&ctx.theme.on_surface, 1.0));
        batch.push_quad(
            Rect::new(rect.x, rect.y, rect.width.min(4.0), 0.0),
            crate::math::CornerRadii::ZERO,
            color,
            0.0,
            z,
        );
    }
}
