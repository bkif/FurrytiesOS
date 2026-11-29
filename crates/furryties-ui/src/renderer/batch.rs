//! `bytemuck::Pod` GPU vertex/instance buffers, scissor stack, and instanced draw batching.

use crate::geometry::rect_intersect;
use crate::math::{ColorRGBA, CornerRadii, Rect};
use bytemuck::{Pod, Zeroable};
use furryties_ipc::types::LiquidGlassUniforms;

/// Standard 2D textured quad vertex.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
}

/// GPU instance payload for a Liquid Glass refractive panel.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GlassInstance {
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    pub tint_rgba: [f32; 4],
    pub rim_rgba: [f32; 4],
    pub shadow_rgba: [f32; 4],
    pub refraction_ior: f32,
    pub chromatic_offset: f32,
    pub blur_radius: f32,
    pub z_index: f32,
}

impl GlassInstance {
    pub fn from_uniforms(rect: Rect, radii: CornerRadii, u: LiquidGlassUniforms, z: f32) -> Self {
        Self {
            rect: [rect.x, rect.y, rect.width, rect.height],
            radii: [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ],
            tint_rgba: u.tint_rgba,
            rim_rgba: u.specular_rim_rgba,
            shadow_rgba: u.shadow_rgba,
            refraction_ior: u.refraction_ior,
            chromatic_offset: u.chromatic_offset,
            blur_radius: u.blur_radius,
            z_index: z,
        }
    }
}

/// GPU instance payload for a solid rounded rectangle or border.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct QuadInstance {
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    pub color: [f32; 4],
    pub border_width: f32,
    pub z_index: f32,
    pub _pad: [f32; 2],
}

/// Hierarchical viewport scissor clipping stack.
#[derive(Debug, Default, Clone)]
pub struct ScissorStack {
    stack: Vec<Rect>,
}

impl ScissorStack {
    pub fn new(viewport: Rect) -> Self {
        Self {
            stack: vec![viewport],
        }
    }

    pub fn current(&self) -> Option<Rect> {
        self.stack.last().copied()
    }

    /// Pushes a clip rect intersected with the current top of stack.
    pub fn push(&mut self, rect: Rect) -> Option<Rect> {
        let clipped = match self.current() {
            Some(top) => rect_intersect(top, rect),
            None => Some(rect),
        };
        if let Some(c) = clipped {
            self.stack.push(c);
        }
        clipped
    }

    pub fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
}

/// Instanced GPU draw batch ready for OpenGL ES 3.0 / wgpu buffer upload.
#[derive(Debug, Default)]
pub struct GpuDrawBatch {
    pub glass_instances: Vec<GlassInstance>,
    pub quad_instances: Vec<QuadInstance>,
    pub scissor: ScissorStack,
}

impl GpuDrawBatch {
    pub fn new(viewport: Rect) -> Self {
        Self {
            glass_instances: Vec::with_capacity(32),
            quad_instances: Vec::with_capacity(128),
            scissor: ScissorStack::new(viewport),
        }
    }

    pub fn clear(&mut self, viewport: Rect) {
        self.glass_instances.clear();
        self.quad_instances.clear();
        self.scissor = ScissorStack::new(viewport);
    }

    pub fn push_glass(&mut self, rect: Rect, radii: CornerRadii, u: LiquidGlassUniforms, z: f32) {
        self.glass_instances
            .push(GlassInstance::from_uniforms(rect, radii, u, z));
    }

    pub fn push_quad(&mut self, rect: Rect, radii: CornerRadii, color: ColorRGBA, border_w: f32, z: f32) {
        self.quad_instances.push(QuadInstance {
            rect: [rect.x, rect.y, rect.width, rect.height],
            radii: [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ],
            color: color.to_array(),
            border_width: border_w,
            z_index: z,
            _pad: [0.0; 2],
        });
    }

    pub fn glass_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.glass_instances)
    }

    pub fn quad_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.quad_instances)
    }
}
