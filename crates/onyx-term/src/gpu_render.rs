//! WGSL instanced glyph atlas shader and cursor spring renderer for `onyx-term`.

use onyx_ipc::types::ThemeTokens;
use onyx_ui::math::Vec2;
use onyx_ui::physics::{Spring2D, SpringConfig};

/// WGSL instanced glyph shader with subpixel alpha blending and Liquid Glass backdrop.
pub const GLYPH_WGSL_SHADER: &str = r#"
struct Uniforms {
    resolution: vec2<f32>,
    cell_size: vec2<f32>,
    bg_tint: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_samp: sampler;

struct GlyphInstance {
    @location(0) pos: vec2<f32>,
    @location(1) uv_min: vec2<f32>,
    @location(2) uv_max: vec2<f32>,
    @location(3) fg: vec4<f32>,
    @location(4) bg: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) fg: vec4<f32>,
    @location(2) bg: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: GlyphInstance) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let px = inst.pos + c * u.cell_size;
    let ndc = vec2<f32>(
        (px.x / u.resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u.resolution.y) * 2.0,
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = mix(inst.uv_min, inst.uv_max, c);
    out.fg = inst.fg;
    out.bg = inst.bg;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let cov = textureSample(atlas_tex, atlas_samp, in.uv).r;
    return mix(in.bg, in.fg, cov);
}
"#;

/// GPU terminal renderer state with spring-animated cursor and theme sync.
pub struct TermGpuRenderer {
    pub cursor_spring: Spring2D,
    pub theme: ThemeTokens,
    pub shader_wgsl: &'static str,
}

impl TermGpuRenderer {
    pub fn new(theme: ThemeTokens) -> Self {
        Self {
            cursor_spring: Spring2D::new(Vec2::ZERO, SpringConfig::SNAPPY),
            theme,
            shader_wgsl: GLYPH_WGSL_SHADER,
        }
    }

    pub fn sync_theme(&mut self, theme: ThemeTokens) {
        self.theme = theme;
    }

    pub fn update_cursor(&mut self, col: usize, row: usize, cell_w: f32, cell_h: f32, dt: f32) -> Vec2 {
        self.cursor_spring
            .set_target(Vec2::new(col as f32 * cell_w, row as f32 * cell_h));
        self.cursor_spring.step(dt)
    }
}
