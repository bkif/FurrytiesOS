//! Derives [`LiquidGlassUniforms`] from a [`ThemeScheme`] for the Onyx OS
//! refractive obsidian glass shader pipeline.

use crate::palette::ThemeScheme;
use onyx_ipc::types::LiquidGlassUniforms;

/// Computes physically-inspired Liquid Glass uniforms adapted to Dark or Light mode.
pub fn compute_glass_uniforms(scheme: &ThemeScheme) -> LiquidGlassUniforms {
    if scheme.dark_mode {
        // Deep obsidian glass tinted subtly by the neutral_variant surface tone.
        let tint_rgb = scheme.neutral_variant.tone(10);
        let rim_rgb = scheme.primary.tone(95);
        LiquidGlassUniforms {
            tint_rgba: tint_rgb.to_rgba_f32(0.66),
            specular_rim_rgba: rim_rgb.to_rgba_f32(0.22),
            shadow_rgba: [0.0, 0.0, 0.0, 0.48],
            blur_radius: 18.0,
            refraction_ior: 1.48,
            chromatic_offset: 0.0025,
            corner_radius: 14.0,
        }
    } else {
        // Frosted crystal glass for light mode.
        let tint_rgb = scheme.neutral.tone(96);
        let rim_rgb = scheme.primary.tone(100);
        LiquidGlassUniforms {
            tint_rgba: tint_rgb.to_rgba_f32(0.72),
            specular_rim_rgba: rim_rgb.to_rgba_f32(0.55),
            shadow_rgba: [0.05, 0.06, 0.10, 0.18],
            blur_radius: 16.0,
            refraction_ior: 1.44,
            chromatic_offset: 0.0018,
            corner_radius: 14.0,
        }
    }
}
