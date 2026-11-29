//! Production GLSL ES 3.00 / WGSL Liquid Glass effect shaders and a topological
//! `RenderGraph` pass scheduler with transient render-target aliasing.
//!
//! Includes:
//! - Analytic Gaussian-convolved rounded-rectangle drop shadow shader
//! - Gradient-border SDF rounded-rectangle shader with anti-aliased bevels
//! - Subpixel / SDF crisp glyph compositing shader
//! - Animated frosted-glass blue-noise grain & Fresnel caustic glass shader
//! - `RenderGraph` declarative multi-pass dependency & resource-lifetime planner

use std::collections::{HashMap, HashSet};

/// GLSL ES 3.00 fragment shader rendering an analytically integrated Gaussian
/// drop shadow under a rounded rectangle (Evans / Wallace closed-form `erf` approximation).
pub const GLSL_ANALYTIC_SHADOW_FRAG: &str = r#"#version 300 es
precision highp float;

in vec2 v_local_pos;
in vec2 v_half_size;
in vec4 v_color;
in float v_radius;
in float v_sigma;

out vec4 o_color;

float erf_approx(float x) {
    float s = sign(x);
    float a = abs(x);
    a = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    a *= a;
    return s - s / (a * a);
}

float rounded_box_shadow_x(float x, float y, float sigma, float corner, vec2 half_size) {
    float delta = min(half_size.y - corner - abs(y), 0.0);
    float curved = half_size.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    vec2 integral = 0.5 + 0.5 * vec2(
        erf_approx((x + curved) / (sqrt(2.0) * sigma)),
        erf_approx((x - curved) / (sqrt(2.0) * sigma))
    );
    return integral.x - integral.y;
}

void main() {
    float sigma = max(v_sigma, 0.5);
    float corner = min(v_radius, min(v_half_size.x, v_half_size.y));
    float low = v_local_pos.y - v_half_size.y;
    float high = v_local_pos.y + v_half_size.y;
    float start = clamp(-3.0 * sigma, low, high);
    float end = clamp(3.0 * sigma, low, high);

    float step_y = (end - start) / 4.0;
    float y = start + step_y * 0.5;
    float alpha = 0.0;
    for (int i = 0; i < 4; i++) {
        float weight = exp(-0.5 * (y * y) / (sigma * sigma)) / (sqrt(2.0 * 3.14159265) * sigma);
        alpha += rounded_box_shadow_x(v_local_pos.x, v_local_pos.y - y, sigma, corner, v_half_size) * weight * step_y;
        y += step_y;
    }
    o_color = vec4(v_color.rgb, v_color.a * clamp(alpha, 0.0, 1.0));
}
"#;

/// GLSL ES 3.00 fragment shader for SDF rounded-rectangle with directional
/// dual-stop gradient border and crisp `fwidth` anti-aliasing.
pub const GLSL_GRADIENT_BORDER_FRAG: &str = r#"#version 300 es
precision highp float;

in vec2 v_local_pos;
in vec2 v_half_size;
in vec4 v_radii;
in vec4 v_fill_color;
in vec4 v_border_start;
in vec4 v_border_end;
in float v_border_width;
in float v_gradient_angle;

out vec4 o_color;

float sd_rounded_box(vec2 p, vec2 b, vec4 r) {
    r.xy = (p.x > 0.0) ? r.xy : r.zw;
    r.x  = (p.y > 0.0) ? r.x  : r.y;
    vec2 q = abs(p) - b + r.x;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r.x;
}

void main() {
    float dist = sd_rounded_box(v_local_pos, v_half_size, v_radii);
    float aa = max(fwidth(dist), 0.75);
    float outer_mask = 1.0 - smoothstep(-aa, aa, dist);
    if (outer_mask <= 0.001) {
        discard;
    }

    float inner_mask = 1.0 - smoothstep(-aa, aa, dist + v_border_width);
    float border_mask = clamp(outer_mask - inner_mask, 0.0, 1.0);

    vec2 dir = vec2(cos(v_gradient_angle), sin(v_gradient_angle));
    vec2 norm_p = v_local_pos / max(v_half_size, vec2(1.0));
    float grad_t = clamp(dot(norm_p, dir) * 0.5 + 0.5, 0.0, 1.0);
    vec4 border_col = mix(v_border_start, v_border_end, grad_t);

    vec4 col = mix(v_fill_color, border_col, border_mask);
    o_color = vec4(col.rgb, col.a * outer_mask);
}
"#;

/// GLSL ES 3.00 fragment shader for crisp SDF glyph / vector icon rendering
/// with stem darkening and optional outline halo for glass contrast.
pub const GLSL_SDF_GLYPH_FRAG: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_atlas;
uniform float u_px_range;

in vec2 v_uv;
in vec4 v_fg_color;
in vec4 v_halo_color;
in float v_halo_width;

out vec4 o_color;

void main() {
    float sd = texture(u_atlas, v_uv).r - 0.5;
    vec2 unit_range = vec2(u_px_range) / vec2(textureSize(u_atlas, 0));
    vec2 screen_tex_size = vec2(1.0) / max(fwidth(v_uv), vec2(1e-5));
    float screen_px_range = max(0.5 * dot(unit_range, screen_tex_size), 1.0);
    float screen_px_dist = screen_px_range * sd;

    float fill_alpha = clamp(screen_px_dist + 0.5, 0.0, 1.0);
    float halo_alpha = clamp(screen_px_dist + 0.5 + v_halo_width, 0.0, 1.0);

    vec4 col = mix(v_halo_color, v_fg_color, fill_alpha);
    o_color = vec4(col.rgb, col.a * max(fill_alpha, halo_alpha * v_halo_color.a));
}
"#;

/// GLSL ES 3.00 Liquid Glass refractive panel shader with animated Interleaved
/// Gradient Noise (IGN) micro-grain, Schlick Fresnel specular rim, chromatic
/// RGB dispersion, and top-edge caustic shimmer.
pub const GLSL_FROSTED_GLASS_NOISE_FRAG: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_backdrop_blur;
uniform vec2 u_resolution;
uniform float u_time;
uniform float u_noise_strength;
uniform float u_backdrop_saturation;
uniform float u_fresnel_power;

in vec2 v_local_pos;
in vec2 v_half_size;
in vec4 v_radii;
in vec4 v_tint_rgba;
in vec4 v_rim_rgba;
in float v_ior;
in float v_chromatic_offset;

out vec4 o_color;

float sd_rounded_box(vec2 p, vec2 b, vec4 r) {
    r.xy = (p.x > 0.0) ? r.xy : r.zw;
    r.x  = (p.y > 0.0) ? r.x  : r.y;
    vec2 q = abs(p) - b + r.x;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r.x;
}

float interleaved_gradient_noise(vec2 frag_coord, float time_seed) {
    vec2 p = frag_coord + fract(time_seed * 0.6180339) * 37.0;
    return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715))));
}

vec3 adjust_saturation(vec3 rgb, float sat) {
    float luma = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
    return mix(vec3(luma), rgb, sat);
}

void main() {
    float d = sd_rounded_box(v_local_pos, v_half_size, v_radii);
    float aa = max(fwidth(d), 0.75);
    float mask = 1.0 - smoothstep(-aa, aa, d);
    if (mask <= 0.001) {
        discard;
    }

    vec2 screen_uv = gl_FragCoord.xy / max(u_resolution, vec2(1.0));
    vec2 edge_grad = normalize(vec2(dFdx(d), dFdy(d)) + vec2(1e-5));
    float edge_band = clamp(1.0 + d / 26.0, 0.0, 1.0);
    float refract_mag = (v_ior - 1.0) * 0.012 * pow(edge_band, 2.0);
    vec2 refracted_uv = screen_uv - edge_grad * refract_mag;

    // Chromatic RGB dispersion near glass curvature boundary
    vec2 disp = edge_grad * v_chromatic_offset * edge_band;
    float r = texture(u_backdrop_blur, clamp(refracted_uv + disp, 0.001, 0.999)).r;
    float g = texture(u_backdrop_blur, clamp(refracted_uv, 0.001, 0.999)).g;
    float b = texture(u_backdrop_blur, clamp(refracted_uv - disp, 0.001, 0.999)).b;
    vec3 backdrop = adjust_saturation(vec3(r, g, b), u_backdrop_saturation);

    // Subtle frosted micro-grain
    float grain = (interleaved_gradient_noise(gl_FragCoord.xy, u_time) - 0.5) * u_noise_strength;
    vec3 glass_rgb = mix(backdrop, v_tint_rgba.rgb, v_tint_rgba.a) + vec3(grain);

    // Schlick-inspired Fresnel rim + subtle top-edge caustic highlight
    float rim_factor = pow(clamp(1.0 + d / 2.2, 0.0, 1.0), u_fresnel_power);
    float top_caustic = smoothstep(-4.0, 0.0, -v_local_pos.y - (v_half_size.y - 2.0)) * 0.16;
    glass_rgb = mix(glass_rgb, v_rim_rgba.rgb, clamp(rim_factor * v_rim_rgba.a + top_caustic, 0.0, 1.0));

    o_color = vec4(glass_rgb, mask);
}
"#;

/// WGSL equivalent of the Furryties Liquid Glass panel shader for `wgpu` clients.
pub const WGSL_LIQUID_GLASS_PANEL: &str = r#"
struct GlassUniforms {
    resolution: vec2<f32>,
    time: f32,
    noise_strength: f32,
    tint_rgba: vec4<f32>,
    rim_rgba: vec4<f32>,
    radii: vec4<f32>,
    ior: f32,
    chromatic_offset: f32,
    backdrop_saturation: f32,
    fresnel_power: f32,
};

@group(0) @binding(0) var<uniform> u: GlassUniforms;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
};

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r_in: vec4<f32>) -> f32 {
    var r = r_in;
    let rx = select(r.zw, r.xy, p.x > 0.0);
    let rad = select(rx.y, rx.x, p.y > 0.0);
    let q = abs(p) - b + vec2<f32>(rad);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - rad;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let d = sd_rounded_box(in.local_pos, in.half_size, u.radii);
    let aa = max(fwidth(d), 0.75);
    let mask = 1.0 - smoothstep(-aa, aa, d);
    if (mask <= 0.001) {
        discard;
    }
    let uv = in.clip_pos.xy / max(u.resolution, vec2<f32>(1.0));
    let edge = clamp(1.0 + d / 24.0, 0.0, 1.0);
    let disp = vec2<f32>(u.chromatic_offset * edge, 0.0);
    let r = textureSample(backdrop_tex, backdrop_sampler, clamp(uv + disp, vec2<f32>(0.001), vec2<f32>(0.999))).r;
    let g = textureSample(backdrop_tex, backdrop_sampler, clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999))).g;
    let b = textureSample(backdrop_tex, backdrop_sampler, clamp(uv - disp, vec2<f32>(0.001), vec2<f32>(0.999))).b;
    let luma = dot(vec3<f32>(r, g, b), vec3<f32>(0.2126, 0.7152, 0.0722));
    let sat_bg = mix(vec3<f32>(luma), vec3<f32>(r, g, b), u.backdrop_saturation);
    let rim = pow(clamp(1.0 + d / 2.0, 0.0, 1.0), u.fresnel_power) * u.rim_rgba.a;
    let mixed = mix(mix(sat_bg, u.tint_rgba.rgb, u.tint_rgba.a), u.rim_rgba.rgb, rim);
    return vec4<f32>(mixed, mask);
}
"#;

/// Render target pixel format specification for [`RenderGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetFormat {
    Rgba8Unorm,
    Rgba16Float,
    R8Unorm,
    Depth24Stencil8,
}

/// Logical transient or external render target declared inside a [`RenderGraph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderTargetSpec {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: TargetFormat,
    pub external: bool,
}

/// Declarative GPU pass node with explicit read/write target dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderPassNode {
    pub name: String,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    pub clear_on_load: bool,
}

/// Physical transient target allocation slot computed via lifetime interval coloring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasedTargetSlot {
    pub slot_id: usize,
    pub width: u32,
    pub height: u32,
    pub format: TargetFormat,
    pub assigned_targets: Vec<String>,
}

/// Compiled execution schedule emitted by [`RenderGraph::compile`].
#[derive(Debug, Clone)]
pub struct CompiledRenderPlan {
    pub execution_order: Vec<RenderPassNode>,
    pub physical_slots: Vec<AliasedTargetSlot>,
    pub peak_vram_bytes: u64,
}

/// Declarative multi-pass render graph scheduler for Kawase blur pyramids,
/// shadow maps, Liquid Glass compositing, and glyph overlay passes.
#[derive(Debug, Default)]
pub struct RenderGraph {
    targets: HashMap<String, RenderTargetSpec>,
    passes: Vec<RenderPassNode>,
}

impl RenderGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn declare_target(&mut self, spec: RenderTargetSpec) {
        self.targets.insert(spec.name.clone(), spec);
    }

    pub fn add_pass(&mut self, pass: RenderPassNode) {
        self.passes.push(pass);
    }

    /// Builds the standard FurrytiesOS Liquid Glass frame graph for a `w x h` viewport
    /// with `blur_levels` Dual-Kawase pyramid steps.
    pub fn standard_liquid_glass_frame(w: u32, h: u32, blur_levels: u32) -> Self {
        let mut g = Self::new();
        let levels = blur_levels.clamp(1, 5);
        g.declare_target(RenderTargetSpec {
            name: "scene_backdrop".into(),
            width: w,
            height: h,
            format: TargetFormat::Rgba16Float,
            external: true,
        });
        g.declare_target(RenderTargetSpec {
            name: "swapchain".into(),
            width: w,
            height: h,
            format: TargetFormat::Rgba8Unorm,
            external: true,
        });

        let mut prev = "scene_backdrop".to_string();
        for level in 1..=levels {
            let lw = (w >> level).max(1);
            let lh = (h >> level).max(1);
            let name = format!("kawase_down_{level}");
            g.declare_target(RenderTargetSpec {
                name: name.clone(),
                width: lw,
                height: lh,
                format: TargetFormat::Rgba16Float,
                external: false,
            });
            g.add_pass(RenderPassNode {
                name: format!("pass_kawase_down_{level}"),
                reads: vec![prev],
                writes: vec![name.clone()],
                clear_on_load: false,
            });
            prev = name;
        }

        for level in (1..levels).rev() {
            let lw = (w >> level).max(1);
            let lh = (h >> level).max(1);
            let name = format!("kawase_up_{level}");
            g.declare_target(RenderTargetSpec {
                name: name.clone(),
                width: lw,
                height: lh,
                format: TargetFormat::Rgba16Float,
                external: false,
            });
            g.add_pass(RenderPassNode {
                name: format!("pass_kawase_up_{level}"),
                reads: vec![prev],
                writes: vec![name.clone()],
                clear_on_load: false,
            });
            prev = name;
        }

        g.add_pass(RenderPassNode {
            name: "pass_glass_composite".into(),
            reads: vec!["scene_backdrop".into(), prev],
            writes: vec!["swapchain".into()],
            clear_on_load: true,
        });
        g.add_pass(RenderPassNode {
            name: "pass_sdf_glyphs".into(),
            reads: vec!["swapchain".into()],
            writes: vec!["swapchain".into()],
            clear_on_load: false,
        });

        g
    }

    /// Topologically sorts passes based on producer-consumer target dependencies
    /// and aliases non-overlapping transient targets with matching dimensions & format.
    pub fn compile(&self) -> Result<CompiledRenderPlan, String> {
        let n = self.passes.len();
        let mut last_writer: HashMap<&str, usize> = HashMap::new();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut indegree = vec![0usize; n];

        for (idx, pass) in self.passes.iter().enumerate() {
            let mut deps = HashSet::new();
            for read in &pass.reads {
                if let Some(&writer) = last_writer.get(read.as_str()) {
                    if writer != idx {
                        deps.insert(writer);
                    }
                }
            }
            for write in &pass.writes {
                if let Some(&prev_writer) = last_writer.get(write.as_str()) {
                    if prev_writer != idx {
                        deps.insert(prev_writer);
                    }
                }
            }
            for dep in deps {
                adj[dep].push(idx);
                indegree[idx] += 1;
            }
            for write in &pass.writes {
                last_writer.insert(write.as_str(), idx);
            }
        }

        // Kahn's algorithm preserving declaration order for ties.
        let mut ready: Vec<usize> = (0..n).filter(|&i| indegree[i] == 0).collect();
        let mut order = Vec::with_capacity(n);
        while !ready.is_empty() {
            ready.sort_unstable();
            let u = ready.remove(0);
            order.push(u);
            for &v in &adj[u] {
                indegree[v] -= 1;
                if indegree[v] == 0 {
                    ready.push(v);
                }
            }
        }

        if order.len() != n {
            return Err("cyclic render pass dependency detected".into());
        }

        let execution_order: Vec<RenderPassNode> =
            order.iter().map(|&i| self.passes[i].clone()).collect();

        // Compute transient target lifetime intervals [first_write, last_use].
        let mut lifetimes: HashMap<&str, (usize, usize)> = HashMap::new();
        for (step, pass) in execution_order.iter().enumerate() {
            for t in pass.reads.iter().chain(pass.writes.iter()) {
                if let Some(spec) = self.targets.get(t) {
                    if spec.external {
                        continue;
                    }
                    lifetimes
                        .entry(t.as_str())
                        .and_modify(|(start, end)| {
                            *start = (*start).min(step);
                            *end = (*end).max(step);
                        })
                        .or_insert((step, step));
                }
            }
        }

        // Greedy interval aliasing for transient targets of identical size & format.
        let mut sorted_targets: Vec<(&str, (usize, usize))> = lifetimes.into_iter().collect();
        sorted_targets.sort_by_key(|(name, (start, _))| (*start, *name));

        let mut slots: Vec<(AliasedTargetSlot, usize)> = Vec::new();
        for (name, (start, end)) in sorted_targets {
            let spec = &self.targets[name];
            if let Some((slot, slot_end)) = slots.iter_mut().find(|(s, se)| {
                s.width == spec.width
                    && s.height == spec.height
                    && s.format == spec.format
                    && *se < start
            }) {
                slot.assigned_targets.push(name.to_string());
                *slot_end = end;
            } else {
                let id = slots.len();
                slots.push((
                    AliasedTargetSlot {
                        slot_id: id,
                        width: spec.width,
                        height: spec.height,
                        format: spec.format,
                        assigned_targets: vec![name.to_string()],
                    },
                    end,
                ));
            }
        }

        let physical_slots: Vec<AliasedTargetSlot> = slots.into_iter().map(|(s, _)| s).collect();
        let peak_vram_bytes: u64 = physical_slots
            .iter()
            .map(|s| {
                let bpp = match s.format {
                    TargetFormat::R8Unorm => 1u64,
                    TargetFormat::Rgba8Unorm | TargetFormat::Depth24Stencil8 => 4u64,
                    TargetFormat::Rgba16Float => 8u64,
                };
                (s.width as u64) * (s.height as u64) * bpp
            })
            .sum();

        Ok(CompiledRenderPlan {
            execution_order,
            physical_slots,
            peak_vram_bytes,
        })
    }
}
