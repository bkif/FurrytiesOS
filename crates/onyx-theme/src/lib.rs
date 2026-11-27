//! Onyx OS Matugen HCT Color Engine & Liquid Glass Theme Generator.
//!
//! Extracts perceptual seed colors from wallpapers using Wu 3D color-space
//! quantization, converts through CIE XYZ / Lab / CAM16-HCT, generates full
//! 13-tone Material/Matugen palettes for Dark and Light modes, derives
//! `LiquidGlassUniforms`, and exports JSON, CSS, and ANSI 16/256 tables.

pub mod color_space;
pub mod export;
pub mod glass_uniforms;
pub mod palette;
pub mod quantize;

use crate::color_space::{Hct, Srgb};
use crate::glass_uniforms::compute_glass_uniforms;
use crate::palette::ThemeScheme;
use crate::quantize::{extract_seed_from_image, extract_seed_from_path};
use onyx_ipc::types::ThemeTokens;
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

/// Builds a complete [`ThemeTokens`] bundle by extracting the dominant perceptual
/// seed color from a wallpaper image on disk.
pub fn theme_from_wallpaper(path: &Path, dark_mode: bool) -> Result<ThemeTokens> {
    let seed = extract_seed_from_path(path)?;
    let scheme = ThemeScheme::from_seed(seed, dark_mode);
    Ok(scheme.to_ipc_tokens(Some(path.to_path_buf())))
}

/// Builds a complete [`ThemeTokens`] bundle from an in-memory decoded image.
pub fn theme_from_dynamic_image(
    img: &image::DynamicImage,
    dark_mode: bool,
) -> ThemeTokens {
    let seed = extract_seed_from_image(img);
    let scheme = ThemeScheme::from_seed(seed, dark_mode);
    scheme.to_ipc_tokens(None)
}

/// Convenience helper returning the HCT representation of a hex color.
pub fn hex_to_hct(hex: &str) -> Result<Hct> {
    Ok(Hct::from_srgb(Srgb::from_hex(hex)?))
}

/// Convenience helper computing [`onyx_ipc::types::LiquidGlassUniforms`] directly from a hex seed.
pub fn glass_uniforms_from_hex(
    seed_hex: &str,
    dark_mode: bool,
) -> Result<onyx_ipc::types::LiquidGlassUniforms> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed(srgb, dark_mode);
    Ok(compute_glass_uniforms(&scheme))
}
