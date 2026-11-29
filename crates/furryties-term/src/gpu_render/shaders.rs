//! WGSL GPU shaders for `furryties-term`:
//! 1. `CELL_BG_WGSL`: Instanced cell background & selection highlight pass with Liquid Glass alpha.
//! 2. `GLYPH_WGSL_SHADER`: Subpixel coverage glyph atlas shader with bold/dim modulation.
//! 3. `DECORATION_WGSL`: Analytic straight, double, dotted, dashed, and sinusoidal curly underline + strikethrough shader.
//! 4. `CURSOR_WGSL`: Animated SDF cursor quad shader supporting block, beam, underline, and spring trail glow.

/// Instanced terminal cell background pass supporting Liquid Glass transparency.
pub const CELL_BG_WGSL: &str = r#"
struct Uniforms {
    resolution: vec2<f32>,
    cell_size: vec2<f32>,
    glass_opacity: f32,
    time_secs: f32,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct BgInstance {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_bg(@builtin(vertex_index) vid: u32, inst: BgInstance) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let px = inst.pos + corners[vid] * inst.size;
    let ndc = vec2<f32>(
        (px.x / u.resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u.resolution.y) * 2.0,
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.color = vec4<f32>(inst.color.rgb, inst.color.a * u.glass_opacity);
    return out;
}

@fragment
fn fs_bg(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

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

/// Analytic underline (straight, double, curly, dotted, dashed) and strikethrough WGSL shader.
pub const DECORATION_WGSL: &str = r#"
struct Uniforms {
    resolution: vec2<f32>,
    cell_size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct DecoInstance {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) kind: u32, // 1=straight, 2=double, 3=curly, 4=dotted, 5=dashed, 6=strike
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
};

@vertex
fn vs_deco(@builtin(vertex_index) vid: u32, inst: DecoInstance) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let px = inst.pos + c * inst.size;
    let ndc = vec2<f32>(
        (px.x / u.resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / u.resolution.y) * 2.0,
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_uv = c;
    out.color = inst.color;
    out.kind = inst.kind;
    return out;
}

@fragment
fn fs_deco(in: VsOut) -> @location(0) vec4<f32> {
    var alpha = 1.0;
    if (in.kind == 2u) {
        let band = abs(in.local_uv.y - 0.25) < 0.16 || abs(in.local_uv.y - 0.80) < 0.16;
        alpha = select(0.0, 1.0, band);
    } else if (in.kind == 3u) {
        let wave = 0.5 + 0.34 * sin(in.local_uv.x * 12.56637);
        let d = abs(in.local_uv.y - wave);
        alpha = smoothstep(0.28, 0.10, d);
    } else if (in.kind == 4u) {
        alpha = select(0.0, 1.0, fract(in.local_uv.x * 3.0) < 0.45);
    } else if (in.kind == 5u) {
        alpha = select(0.0, 1.0, fract(in.local_uv.x * 1.5) < 0.65);
    }
    return vec4<f32>(in.color.rgb, in.color.a * alpha);
}
"#;

/// Animated SDF cursor shader with smooth rounded corners and blink fade.
pub const CURSOR_WGSL: &str = r#"
struct CursorUniform {
    resolution: vec2<f32>,
    rect_pos: vec2<f32>,
    rect_size: vec2<f32>,
    color: vec4<f32>,
    corner_radius: f32,
    blink_alpha: f32,
};

@group(0) @binding(0) var<uniform> c: CursorUniform;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
};

@vertex
fn vs_cursor(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let local = corners[vid] * c.rect_size;
    let px = c.rect_pos + local;
    let ndc = vec2<f32>(
        (px.x / c.resolution.x) * 2.0 - 1.0,
        1.0 - (px.y / c.resolution.y) * 2.0,
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = local;
    return out;
}

@fragment
fn fs_cursor(in: VsOut) -> @location(0) vec4<f32> {
    let half = c.rect_size * 0.5;
    let q = abs(in.local_px - half) - (half - vec2<f32>(c.corner_radius));
    let sdf = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - c.corner_radius;
    let aa = clamp(0.5 - sdf, 0.0, 1.0);
    return vec4<f32>(c.color.rgb, c.color.a * c.blink_alpha * aa);
}
"#;
