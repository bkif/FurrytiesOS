//! Onyx OS Matugen HCT Color Engine & Liquid Glass Theme Generator.
//!
//! Provides exact CIE 1931 XYZ, CIE L*a*b*, Oklab, CIEDE2000, CIE CAM16, and
//! gamut-solving HCT color science; Xiaolin Wu 3D variance quantization paired
//! with weighted Lab K-Means (`QuantizerWsmeans`) and hue-excitement seed
//! scoring; 26-stop Material Design 3 tonal palettes across 7 dynamic scheme
//! variants with WCAG 2.1 / APCA contrast enforcement; physically grounded
//! Liquid Glass shader uniform presets; and 11-format theme exporters.

pub mod color;
pub mod color_space;
pub mod export;
pub mod glass;
pub mod glass_uniforms;
pub mod palette;
pub mod quantize;

use crate::color::{Hct, Srgb};
use crate::glass::{compute_glass_uniforms, compute_glass_uniforms_with_preset, GlassPreset};
use crate::palette::{ContrastLevel, SchemeConfig, SchemeVariant, ThemeScheme};
use crate::quantize::{extract_seed_from_image, extract_seed_from_path};
use onyx_ipc::types::{LiquidGlassUniforms, ThemeTokens};
use std::path::Path;
use thiserror::Error;

/// Unified error type for `onyx-theme`.
#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("image decode error: {0}")]
    Image(#[from] image::ImageError),

    #[error("invalid hex color '{0}'")]
    InvalidHex(String),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, ThemeError>;

/// Builds a complete [`ThemeTokens`] bundle from a hex seed color (e.g. `#6750A4`).
pub fn theme_from_hex(seed_hex: &str, dark_mode: bool) -> Result<ThemeTokens> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed(srgb, dark_mode);
    Ok(scheme.to_ipc_tokens(None))
}

/// Builds a [`ThemeTokens`] bundle from a hex seed using an explicit [`SchemeVariant`],
/// [`ContrastLevel`], and [`GlassPreset`].
pub fn theme_from_hex_configured(
    seed_hex: &str,
    dark_mode: bool,
    variant: SchemeVariant,
    contrast: ContrastLevel,
    preset: GlassPreset,
) -> Result<ThemeTokens> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed_with_config(
        srgb,
        SchemeConfig {
            dark_mode,
            variant,
            contrast,
        },
    );
    let mut tokens = scheme.to_ipc_tokens(None);
    tokens.glass = compute_glass_uniforms_with_preset(&scheme, preset).base;
    Ok(tokens)
}

/// Builds a complete [`ThemeTokens`] bundle by extracting the dominant perceptual
/// seed color from a wallpaper image on disk.
pub fn theme_from_wallpaper(path: &Path, dark_mode: bool) -> Result<ThemeTokens> {
    let seed = extract_seed_from_path(path)?;
    let scheme = ThemeScheme::from_seed(seed, dark_mode);
    Ok(scheme.to_ipc_tokens(Some(path.to_path_buf())))
}

/// Builds a complete [`ThemeTokens`] bundle from an in-memory decoded image.
pub fn theme_from_dynamic_image(img: &image::DynamicImage, dark_mode: bool) -> ThemeTokens {
    let seed = extract_seed_from_image(img);
    let scheme = ThemeScheme::from_seed(seed, dark_mode);
    scheme.to_ipc_tokens(None)
}

/// Convenience helper returning the exact CAM16-HCT representation of a hex color.
pub fn hex_to_hct(hex: &str) -> Result<Hct> {
    Ok(Hct::from_srgb(Srgb::from_hex(hex)?))
}

/// Convenience helper computing [`LiquidGlassUniforms`] directly from a hex seed.
pub fn glass_uniforms_from_hex(seed_hex: &str, dark_mode: bool) -> Result<LiquidGlassUniforms> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed(srgb, dark_mode);
    Ok(compute_glass_uniforms(&scheme))
}
