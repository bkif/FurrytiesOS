//! Dual-Kawase blur FBO pyramid planner and Liquid Glass window border shader pass.

use furryties_ipc::types::LiquidGlassUniforms;
use furryties_ui::math::Rect;
use furryties_ui::renderer::shaders::{
    KAWASE_DOWNSAMPLE_FRAG, KAWASE_UPSAMPLE_FRAG, LIQUID_GLASS_FRAG, QUAD_VERTEX_SHADER,
};

/// A single FBO mip level in the Dual-Kawase blur pyramid.
#[derive(Debug, Clone, Copy)]
pub struct BlurMipLevel {
    pub width: u32,
    pub height: u32,
    pub offset: f32,
}

/// Manages the Dual-Kawase downsample/upsample FBO chain and active glass uniforms.
#[derive(Debug, Clone)]
pub struct GlassRenderPass {
    pub mip_chain: Vec<BlurMipLevel>,
    pub uniforms: LiquidGlassUniforms,
    pub vertex_src: &'static str,
    pub downsample_src: &'static str,
    pub upsample_src: &'static str,
    pub glass_frag_src: &'static str,
}

impl GlassRenderPass {
    pub fn new(output_w: u32, output_h: u32, uniforms: LiquidGlassUniforms) -> Self {
        let mut pass = Self {
            mip_chain: Vec::new(),
            uniforms,
            vertex_src: QUAD_VERTEX_SHADER,
            downsample_src: KAWASE_DOWNSAMPLE_FRAG,
            upsample_src: KAWASE_UPSAMPLE_FRAG,
            glass_frag_src: LIQUID_GLASS_FRAG,
        };
        pass.resize(output_w, output_h);
        pass
    }

    pub fn resize(&mut self, output_w: u32, output_h: u32) {
        self.mip_chain.clear();
        let mut w = (output_w / 2).max(1);
        let mut h = (output_h / 2).max(1);
        for level in 0..4 {
            self.mip_chain.push(BlurMipLevel {
                width: w,
                height: h,
                offset: 1.5 + level as f32 * 0.75,
            });
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
    }

    pub fn update_uniforms(&mut self, uniforms: LiquidGlassUniforms) {
        self.uniforms = uniforms;
    }

    /// Computes the outer decoration rect for a focused or unfocused window.
    pub fn decoration_rect(&self, window_rect: Rect, border_px: f32) -> Rect {
        Rect::new(
            window_rect.x - border_px,
            window_rect.y - border_px,
            window_rect.width + border_px * 2.0,
            window_rect.height + border_px * 2.0,
        )
    }
}
