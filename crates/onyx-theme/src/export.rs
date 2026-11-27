//! Theme exporters: JSON, CSS custom properties, and terminal ANSI 16/256 tables.

use crate::color_space::{Hct, Srgb};
use crate::palette::ThemeScheme;
use crate::Result;

/// Serializes a [`ThemeScheme`] to pretty-printed JSON.
pub fn to_json(scheme: &ThemeScheme) -> Result<String> {
    let tokens = scheme.to_ipc_tokens(None);
    Ok(serde_json::to_string_pretty(&tokens)?)
}

/// Serializes a [`ThemeScheme`] to CSS custom properties (`:root { --onyx-*: ...; }`).
pub fn to_css(scheme: &ThemeScheme) -> String {
    let t = scheme.to_ipc_tokens(None);
    format!(
        ":root {{\n\
         \x20 --onyx-seed: {seed};\n\
         \x20 --onyx-primary: {primary};\n\
         \x20 --onyx-on-primary: {on_primary};\n\
         \x20 --onyx-primary-container: {primary_container};\n\
         \x20 --onyx-on-primary-container: {on_primary_container};\n\
         \x20 --onyx-secondary: {secondary};\n\
         \x20 --onyx-on-secondary: {on_secondary};\n\
         \x20 --onyx-tertiary: {tertiary};\n\
         \x20 --onyx-surface: {surface};\n\
         \x20 --onyx-surface-container: {surface_container};\n\
         \x20 --onyx-on-surface: {on_surface};\n\
         \x20 --onyx-on-surface-variant: {on_surface_variant};\n\
         \x20 --onyx-outline: {outline};\n\
         \x20 --onyx-error: {error};\n\
         \x20 --onyx-glass-blur: {blur}px;\n\
         \x20 --onyx-glass-radius: {radius}px;\n\
         }}\n",
        seed = t.seed_hex,
        primary = t.primary,
        on_primary = t.on_primary,
        primary_container = t.primary_container,
        on_primary_container = t.on_primary_container,
        secondary = t.secondary,
        on_secondary = t.on_secondary,
        tertiary = t.tertiary,
        surface = t.surface,
        surface_container = t.surface_container,
        on_surface = t.on_surface,
        on_surface_variant = t.on_surface_variant,
        outline = t.outline,
        error = t.error,
        blur = t.glass.blur_radius,
        radius = t.glass.corner_radius,
    )
}

/// Generates a harmonized 16-color ANSI terminal palette from the scheme.
pub fn generate_ansi_16(scheme: &ThemeScheme) -> [String; 16] {
    let base_tone = if scheme.dark_mode { 72.0 } else { 42.0 };
    let bright_tone = if scheme.dark_mode { 84.0 } else { 32.0 };
    let chroma = 44.0;

    let bg = scheme.surface_color().to_hex();
    let fg = scheme.on_surface_color().to_hex();
    let dim_fg = scheme.neutral_variant.tone(if scheme.dark_mode { 45 } else { 55 }).to_hex();
    let bright_fg = scheme.neutral.tone(if scheme.dark_mode { 98 } else { 5 }).to_hex();

    [
        bg,
        Hct::new(25.0, chroma, base_tone).to_srgb().to_hex(),  // red
        Hct::new(140.0, chroma, base_tone).to_srgb().to_hex(), // green
        Hct::new(85.0, chroma, base_tone).to_srgb().to_hex(),  // yellow
        Hct::new(250.0, chroma, base_tone).to_srgb().to_hex(), // blue
        scheme.primary_color().to_hex(),                       // magenta/accent
        Hct::new(195.0, chroma, base_tone).to_srgb().to_hex(), // cyan
        fg,
        dim_fg,
        Hct::new(25.0, chroma + 8.0, bright_tone).to_srgb().to_hex(),
        Hct::new(140.0, chroma + 8.0, bright_tone).to_srgb().to_hex(),
        Hct::new(85.0, chroma + 8.0, bright_tone).to_srgb().to_hex(),
        Hct::new(250.0, chroma + 8.0, bright_tone).to_srgb().to_hex(),
        scheme.tertiary_color().to_hex(),
        Hct::new(195.0, chroma + 8.0, bright_tone).to_srgb().to_hex(),
        bright_fg,
    ]
}

/// Generates a full 256-color xterm palette where indices `0..16` are harmonized
/// with `scheme`, `16..232` form the 6x6x6 color cube, and `232..256` form the
/// 24-step grayscale ramp.
pub fn generate_ansi_256(scheme: &ThemeScheme) -> Vec<Srgb> {
    let mut table = Vec::with_capacity(256);
    for hex in &generate_ansi_16(scheme) {
        table.push(Srgb::from_hex(hex).unwrap_or(Srgb::new(255, 255, 255)));
    }
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    for r in LEVELS {
        for g in LEVELS {
            for b in LEVELS {
                table.push(Srgb::new(r, g, b));
            }
        }
    }
    for i in 0..24u8 {
        let v = 8 + i * 10;
        table.push(Srgb::new(v, v, v));
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_json_css_and_ansi256() {
        let scheme = ThemeScheme::from_seed(Srgb::from_hex("#7C4DFF").unwrap(), true);
        let json = to_json(&scheme).unwrap();
        assert!(json.contains("\"seed_hex\""));
        let css = to_css(&scheme);
        assert!(css.contains("--onyx-primary:"));
        let ansi = generate_ansi_256(&scheme);
        assert_eq!(ansi.len(), 256);
    }
}
