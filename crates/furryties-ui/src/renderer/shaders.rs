//! GLSL ES 3.00 shaders for FurrytiesOS Liquid Glass rendering:
//! - Dual-Kawase multi-pass downsample & upsample blur
//! - Normal-mapped edge refraction + RGB chromatic dispersion
//! - 1px top-left Fresnel specular rim highlight

/// Fullscreen quad vertex shader shared by Dual-Kawase blur passes.
pub const QUAD_VERTEX_SHADER: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;

out vec2 v_uv;

void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

/// Dual-Kawase downsample fragment shader (5-tap kernel).
pub const KAWASE_DOWNSAMPLE_FRAG: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_tex;
uniform vec2 u_halfpixel;
uniform float u_offset;

in vec2 v_uv;
out vec4 o_color;

void main() {
    vec2 off = u_halfpixel * u_offset;
    vec4 sum = texture(u_tex, v_uv) * 4.0;
    sum += texture(u_tex, v_uv - off);
    sum += texture(u_tex, v_uv + off);
    sum += texture(u_tex, v_uv + vec2(off.x, -off.y));
    sum += texture(u_tex, v_uv - vec2(off.x, -off.y));
    o_color = sum / 8.0;
}
"#;

/// Dual-Kawase upsample fragment shader (8-tap tent kernel).
pub const KAWASE_UPSAMPLE_FRAG: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_tex;
uniform vec2 u_halfpixel;
uniform float u_offset;

in vec2 v_uv;
out vec4 o_color;

void main() {
    vec2 off = u_halfpixel * u_offset;
    vec4 sum = texture(u_tex, v_uv + vec2(-off.x * 2.0, 0.0));
    sum += texture(u_tex, v_uv + vec2(-off.x, off.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(0.0, off.y * 2.0));
    sum += texture(u_tex, v_uv + vec2(off.x, off.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(off.x * 2.0, 0.0));
    sum += texture(u_tex, v_uv + vec2(off.x, -off.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(0.0, -off.y * 2.0));
    sum += texture(u_tex, v_uv + vec2(-off.x, -off.y)) * 2.0;
    o_color = sum / 12.0;
}
"#;

/// Liquid Glass panel fragment shader featuring signed-distance rounded corners,
/// normal-mapped edge refraction, subtle RGB chromatic dispersion, obsidian tint,
/// and a crisp 1px top-left Fresnel specular border.
pub const LIQUID_GLASS_FRAG: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_blurred_bg;
uniform vec2 u_resolution;
uniform vec4 u_rect;           // x, y, width, height in logical px
uniform float u_corner_radius;
uniform vec4 u_tint_rgba;
uniform vec4 u_specular_rim_rgba;
uniform float u_refraction_ior;
uniform float u_chromatic_offset;

in vec2 v_uv;
out vec4 o_color;

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 local_px = v_uv * u_rect.zw;
    vec2 half_size = u_rect.zw * 0.5;
    vec2 p = local_px - half_size;
    float radius = min(u_corner_radius, min(half_size.x, half_size.y));

    float dist = sd_rounded_box(p, half_size, radius);
    float mask = 1.0 - smoothstep(-0.75, 0.75, dist);
    if (mask <= 0.001) {
        discard;
    }

    // Approximate inward bevel normal near the panel perimeter
    vec2 grad = normalize(p + vec2(1e-5));
    float edge_factor = smoothstep(-18.0, 0.0, dist);
    vec2 refract_uv = (u_rect.xy + local_px) / u_resolution;
    vec2 disp = grad * edge_factor * (u_refraction_ior - 1.0) * 0.008;

    // Subtle RGB chromatic dispersion along the refracted bevel
    float r = texture(u_blurred_bg, refract_uv + disp + vec2(u_chromatic_offset, 0.0)).r;
    float g = texture(u_blurred_bg, refract_uv + disp).g;
    float b = texture(u_blurred_bg, refract_uv + disp - vec2(u_chromatic_offset, 0.0)).b;
    vec3 refracted = vec3(r, g, b);

    // Backdrop vibrancy lift so wallpaper hues glow through smoked glass instead of muddying
    float luma = dot(refracted, vec3(0.2126, 0.7152, 0.0722));
    refracted = clamp(mix(vec3(luma), refracted, 1.32) * 1.04, 0.0, 1.0);

    // Blend layered translucent glass tint
    vec3 glass = mix(refracted, u_tint_rgba.rgb, u_tint_rgba.a);

    // Soft internal top-edge luminous sheen (tactile curved glass falloff)
    float top_sheen = pow(clamp(1.0 - v_uv.y, 0.0, 1.0), 3.0) * 0.075;
    glass += vec3(1.0) * top_sheen;

    // Subtle frosted micro-grain dithering to prevent dark gradient banding
    float grain = (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) * 0.014;
    glass += vec3(grain);

    // Directional 1px top-left Fresnel specular rim highlight (bright top/left -> soft bottom/right)
    float rim = smoothstep(-1.6, -0.25, dist) * (1.0 - smoothstep(-0.25, 0.6, dist));
    float top_left = clamp(dot(normalize(-grad), normalize(vec2(1.0, 1.0))) * 0.65 + 0.35, 0.0, 1.0);
    float spec_alpha = mix(0.08, max(0.28, u_specular_rim_rgba.a), top_left);
    vec3 rim_color = mix(u_specular_rim_rgba.rgb, vec3(1.0), 0.55 * top_left);
    glass += rim_color * (spec_alpha * rim);

    o_color = vec4(clamp(glass, 0.0, 1.0), mask);
}
"#;

