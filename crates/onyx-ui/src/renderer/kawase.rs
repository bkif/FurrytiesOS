//! Multi-pass Dual-Kawase blur FBO pyramid planner and uniform calculator.

use crate::renderer::shaders::{KAWASE_DOWNSAMPLE_FRAG, KAWASE_UPSAMPLE_FRAG, QUAD_VERTEX_SHADER};
use bytemuck::{Pod, Zeroable};

/// GPU uniform block for a single Dual-Kawase downsample or upsample pass.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct KawasePassUniforms {
    pub half_pixel: [f32; 2],
    pub offset: f32,
    pub _pad: f32,
}

/// Direction of a pass in the Dual-Kawase pyramid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KawaseDirection {
    Downsample,
    Upsample,
}

/// A single scheduled FBO render pass in the blur chain.
#[derive(Debug, Clone, Copy)]
pub struct KawasePassDesc {
    pub direction: KawaseDirection,
    pub src_level: usize,
    pub dst_level: usize,
    pub dst_width: u32,
    pub dst_height: u32,
    pub uniforms: KawasePassUniforms,
}

/// Plans a symmetric downsample + upsample Dual-Kawase blur pyramid for any viewport.
#[derive(Debug, Clone)]
pub struct DualKawasePlanner {
    pub iterations: usize,
    pub blur_radius: f32,
    pub level_sizes: Vec<(u32, u32)>,
    pub passes: Vec<KawasePassDesc>,
}

impl DualKawasePlanner {
    pub fn new(width: u32, height: u32, iterations: usize, blur_radius: f32) -> Self {
        let mut planner = Self {
            iterations: iterations.clamp(1, 6),
            blur_radius: blur_radius.max(0.5),
            level_sizes: Vec::new(),
            passes: Vec::new(),
        };
        planner.rebuild(width, height);
        planner
    }

    pub fn rebuild(&mut self, width: u32, height: u32) {
        self.level_sizes.clear();
        self.passes.clear();

        let mut w = width.max(1);
        let mut h = height.max(1);
        self.level_sizes.push((w, h));
        for _ in 0..self.iterations {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            self.level_sizes.push((w, h));
        }

        let base_offset = (self.blur_radius / (self.iterations as f32 * 3.0)).clamp(0.75, 4.0);

        // Downsample passes: 0 -> 1 -> ... -> N
        for i in 0..self.iterations {
            let (dw, dh) = self.level_sizes[i + 1];
            self.passes.push(KawasePassDesc {
                direction: KawaseDirection::Downsample,
                src_level: i,
                dst_level: i + 1,
                dst_width: dw,
                dst_height: dh,
                uniforms: KawasePassUniforms {
                    half_pixel: [0.5 / dw as f32, 0.5 / dh as f32],
                    offset: base_offset + i as f32 * 0.4,
                    _pad: 0.0,
                },
            });
        }

        // Upsample passes: N -> N-1 -> ... -> 0
        for i in (0..self.iterations).rev() {
            let (dw, dh) = self.level_sizes[i];
            self.passes.push(KawasePassDesc {
                direction: KawaseDirection::Upsample,
                src_level: i + 1,
                dst_level: i,
                dst_width: dw,
                dst_height: dh,
                uniforms: KawasePassUniforms {
                    half_pixel: [0.5 / dw as f32, 0.5 / dh as f32],
                    offset: base_offset + i as f32 * 0.4,
                    _pad: 0.0,
                },
            });
        }
    }

    pub fn shader_sources() -> (&'static str, &'static str, &'static str) {
        (QUAD_VERTEX_SHADER, KAWASE_DOWNSAMPLE_FRAG, KAWASE_UPSAMPLE_FRAG)
    }
}
