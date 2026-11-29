//! Configurable Liquid Glass card and pill container widget.

use crate::color::LiquidGlassMaterial;
use crate::math::{CornerRadii, Rect};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Refractive glass container supporting card (`14px`) and pill (`999px`) radii.
#[derive(Debug, Clone)]
pub struct GlassPanelWidget {
    pub id: u64,
    pub radii: CornerRadii,
    pub material: LiquidGlassMaterial,
}

impl GlassPanelWidget {
    pub fn card(id: u64) -> Self {
        Self {
            id,
            radii: CornerRadii::CARD,
            material: LiquidGlassMaterial::OBSIDIAN,
        }
    }

    pub fn pill(id: u64) -> Self {
        Self {
            id,
            radii: CornerRadii::PILL,
            material: LiquidGlassMaterial::OBSIDIAN,
        }
    }
}

impl StatefulWidget for GlassPanelWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, _ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, self.radii, self.material.to_uniforms(), z);
    }
}
