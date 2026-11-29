//! JSON & W3C Design Tokens Format (DTCG) exporters for [`ThemeScheme`].

use crate::glass::compute_glass_uniforms;
use crate::palette::{ThemeScheme, TonalPalette};
use crate::Result;
use serde_json::{json, Value};

/// Serializes a [`ThemeScheme`] into FurrytiesOS / Matugen canonical pretty JSON
/// including semantic tokens, all 6 extended tonal ramps, ANSI-16, and glass uniforms.
pub fn export_json(scheme: &ThemeScheme) -> Result<String> {
    let glass = compute_glass_uniforms(scheme);
    let t = &scheme.tokens;

    let mut colors = serde_json::Map::new();
    for (k, v) in [
        ("primary", t.primary),
        ("on_primary", t.on_primary),
        ("primary_container", t.primary_container),
        ("on_primary_container", t.on_primary_container),
        ("inverse_primary", t.inverse_primary),
        ("secondary", t.secondary),
        ("on_secondary", t.on_secondary),
        ("secondary_container", t.secondary_container),
        ("on_secondary_container", t.on_secondary_container),
        ("tertiary", t.tertiary),
        ("on_tertiary", t.on_tertiary),
        ("tertiary_container", t.tertiary_container),
        ("on_tertiary_container", t.on_tertiary_container),
        ("error", t.error),
        ("on_error", t.on_error),
        ("error_container", t.error_container),
        ("on_error_container", t.on_error_container),
        ("background", t.background),
        ("on_background", t.on_background),
        ("surface", t.surface),
        ("surface_dim", t.surface_dim),
        ("surface_bright", t.surface_bright),
        ("surface_container_lowest", t.surface_container_lowest),
        ("surface_container_low", t.surface_container_low),
        ("surface_container", t.surface_container),
        ("surface_container_high", t.surface_container_high),
        ("surface_container_highest", t.surface_container_highest),
        ("on_surface", t.on_surface),
        ("on_surface_variant", t.on_surface_variant),
        ("inverse_surface", t.inverse_surface),
        ("inverse_on_surface", t.inverse_on_surface),
        ("outline", t.outline),
        ("outline_variant", t.outline_variant),
        ("success", t.success),
        ("warning", t.warning),
        ("info", t.info),
    ] {
        colors.insert(k.to_string(), Value::String(v.to_hex()));
    }

    let payload = json!({
        "schema": "furryties-theme/v2",
        "seed": scheme.seed.to_hex(),
        "seed_hct": {
            "hue": round2(scheme.seed_hct.hue),
            "chroma": round2(scheme.seed_hct.chroma),
            "tone": round2(scheme.seed_hct.tone),
        },
        "dark_mode": scheme.dark_mode,
        "variant": scheme.variant.to_string(),
        "contrast": format!("{:?}", scheme.contrast),
        "colors": Value::Object(colors),
        "palettes": {
            "primary": palette_to_json(&scheme.primary),
            "secondary": palette_to_json(&scheme.secondary),
            "tertiary": palette_to_json(&scheme.tertiary),
            "neutral": palette_to_json(&scheme.neutral),
            "neutral_variant": palette_to_json(&scheme.neutral_variant),
            "error": palette_to_json(&scheme.error),
        },
        "ansi_16": scheme.ansi_16.iter().map(|c| c.to_hex()).collect::<Vec<_>>(),
        "glass": glass,
    });

    Ok(serde_json::to_string_pretty(&payload)?)
}

/// Exports the scheme using the W3C Design Tokens Community Group (`$value` / `$type`) schema.
pub fn export_design_tokens_json(scheme: &ThemeScheme) -> Result<String> {
    let t = &scheme.tokens;
    let tok = |hex: String| json!({ "$type": "color", "$value": hex });

    let doc = json!({
        "furryties": {
            "$description": "FurrytiesOS Matugen HCT Design Tokens",
            "color": {
                "primary": tok(t.primary.to_hex()),
                "onPrimary": tok(t.on_primary.to_hex()),
                "primaryContainer": tok(t.primary_container.to_hex()),
                "onPrimaryContainer": tok(t.on_primary_container.to_hex()),
                "secondary": tok(t.secondary.to_hex()),
                "onSecondary": tok(t.on_secondary.to_hex()),
                "tertiary": tok(t.tertiary.to_hex()),
                "surface": tok(t.surface.to_hex()),
                "surfaceContainerLow": tok(t.surface_container_low.to_hex()),
                "surfaceContainer": tok(t.surface_container.to_hex()),
                "surfaceContainerHigh": tok(t.surface_container_high.to_hex()),
                "onSurface": tok(t.on_surface.to_hex()),
                "onSurfaceVariant": tok(t.on_surface_variant.to_hex()),
                "outline": tok(t.outline.to_hex()),
                "error": tok(t.error.to_hex()),
                "success": tok(t.success.to_hex()),
                "warning": tok(t.warning.to_hex()),
                "info": tok(t.info.to_hex()),
            }
        }
    });

    Ok(serde_json::to_string_pretty(&doc)?)
}

fn palette_to_json(palette: &TonalPalette) -> Value {
    let mut map = serde_json::Map::new();
    for (&tone, &color) in &palette.tones {
        map.insert(tone.to_string(), Value::String(color.to_hex()));
    }
    Value::Object(map)
}

#[inline]
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
