//! Physically grounded Liquid Glass shader uniform computation from a [`ThemeScheme`].
//!
//! Computes `tint_rgba`, Fresnel specular rim lighting, soft elevation drop shadow,
//! Kawase blur radius, optical index of refraction (IOR), chromatic dispersion offset,
//! and rounded-rect corner radius, plus extended PBR glass parameters for `furryties-compositor`
//! and `furryties-ui`.

use crate::color::Srgb;
use crate::glass::presets::{GlassMaterialProfile, GlassPreset};
use crate::palette::ThemeScheme;
use furryties_ipc::types::LiquidGlassUniforms;
use serde::{Deserialize, Serialize};

/// Extended GPU-ready Liquid Glass uniform block (`std140` / WGSL-aligned layout)
/// supplementing the core IPC [`LiquidGlassUniforms`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExtendedGlassUniforms {
    pub base: LiquidGlassUniforms,
    /// Top-edge inner caustic highlight (`[r, g, b, a]`).
    pub caustic_highlight_rgba: [f32; 4],
    /// Accent glow tint applied to focused windows and active dock tiles.
    pub focus_glow_rgba: [f32; 4],
    /// Micro-grain frosted noise intensity (`0.0..=0.12`).
    pub noise_grain_strength: f32,
    /// Backdrop saturation multiplier (`0.8..=1.8`).
    pub backdrop_saturation: f32,
    /// Fresnel exponent controlling edge rim rolloff (`1.5..=6.0`).
    pub fresnel_power: f32,
    /// Dual-pass Kawase downsample iterations (`2..=6`).
    pub kawase_passes: u32,
}

/// Computes the canonical [`LiquidGlassUniforms`] for a [`ThemeScheme`] using the
/// default preset appropriate for Dark (`FrostedObsidian`) or Light (`CrystalDaylight`) mode.
pub fn compute_glass_uniforms(scheme: &ThemeScheme) -> LiquidGlassUniforms {
    let preset = if scheme.dark_mode {
        GlassPreset::FrostedObsidian
    } else {
        GlassPreset::CrystalDaylight
    };
    compute_glass_uniforms_with_preset(scheme, preset).base
}

/// Computes complete [`ExtendedGlassUniforms`] by marrying the active [`ThemeScheme`]'s
/// perceptual colors with an optical [`GlassPreset`].
pub fn compute_glass_uniforms_with_preset(
    scheme: &ThemeScheme,
    preset: GlassPreset,
) -> ExtendedGlassUniforms {
    let profile: GlassMaterialProfile = preset.profile(scheme.dark_mode);

    // Blend surface container with subtle primary seed tint in linear RGB for physical glass tint.
    let tint_color = scheme
        .tokens
        .surface_container
        .blend_linear(scheme.tokens.primary, profile.accent_tint_mix as f64);

    // Specular rim uses primary highlight blended toward crisp white in dark mode, or neutral outline in light mode.
    let rim_base = if scheme.dark_mode {
        scheme.tokens.primary.blend_linear(Srgb::WHITE, 0.72)
    } else {
        scheme.tokens.primary.blend_linear(Srgb::WHITE, 0.85)
    };

    // Shadow uses ultra-deep neutral tinted with seed hue rather than flat gray.
    let shadow_color = scheme
        .neutral
        .tone(4)
        .blend_linear(Srgb::BLACK, if scheme.dark_mode { 0.82 } else { 0.55 });

    // Adaptive chroma boost: highly vivid wallpapers get slightly subtler dispersion
    // to prevent color fringing, while low-chroma wallpapers get extra specular sparkle.
    let chroma_factor = (scheme.seed_hct.chroma / 64.0).clamp(0.25, 1.25) as f32;
    let chromatic_offset = (profile.chromatic_offset * (1.15 - 0.25 * chroma_factor))
        .clamp(0.0, 0.008);

    let base = LiquidGlassUniforms {
        tint_rgba: tint_color.to_rgba_f32(profile.tint_alpha),
        specular_rim_rgba: rim_base.to_rgba_f32(profile.specular_rim_alpha),
        shadow_rgba: shadow_color.to_rgba_f32(profile.shadow_alpha),
        blur_radius: profile.blur_radius,
        refraction_ior: profile.refraction_ior,
        chromatic_offset,
        corner_radius: profile.corner_radius,
    };

    let caustic = scheme.tokens.tertiary.blend_linear(Srgb::WHITE, 0.65);
    let focus_glow = scheme.tokens.primary;

    ExtendedGlassUniforms {
        base,
        caustic_highlight_rgba: caustic.to_rgba_f32(profile.caustic_alpha),
        focus_glow_rgba: focus_glow.to_rgba_f32(if scheme.dark_mode { 0.38 } else { 0.28 }),
        noise_grain_strength: profile.noise_grain_strength,
        backdrop_saturation: profile.backdrop_saturation,
        fresnel_power: profile.fresnel_power,
        kawase_passes: profile.kawase_passes,
    }
}

/// Smoothly interpolates between two [`LiquidGlassUniforms`] snapshots for animated
/// dark/light or wallpaper transitions (`t` in `0.0..=1.0`).
pub fn interpolate_glass_uniforms(
    a: &LiquidGlassUniforms,
    b: &LiquidGlassUniforms,
    t: f32,
) -> LiquidGlassUniforms {
    let t = t.clamp(0.0, 1.0);
    let lerp4 = |x: [f32; 4], y: [f32; 4]| -> [f32; 4] {
        [
            x[0] + (y[0] - x[0]) * t,
            x[1] + (y[1] - x[1]) * t,
            x[2] + (y[2] - x[2]) * t,
            x[3] + (y[3] - x[3]) * t,
        ]
    };
    let lerp = |x: f32, y: f32| x + (y - x) * t;

    LiquidGlassUniforms {
        tint_rgba: lerp4(a.tint_rgba, b.tint_rgba),
        specular_rim_rgba: lerp4(a.specular_rim_rgba, b.specular_rim_rgba),
        shadow_rgba: lerp4(a.shadow_rgba, b.shadow_rgba),
        blur_radius: lerp(a.blur_radius, b.blur_radius),
        refraction_ior: lerp(a.refraction_ior, b.refraction_ior),
        chromatic_offset: lerp(a.chromatic_offset, b.chromatic_offset),
        corner_radius: lerp(a.corner_radius, b.corner_radius),
    }
}
