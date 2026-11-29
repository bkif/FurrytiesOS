//! FurrytiesOS Matugen HCT Color Engine & Liquid Glass Theme Generator.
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
use furryties_ipc::types::{LiquidGlassUniforms, ThemeTokens};
use std::path::Path;
use thiserror::Error;

/// Unified error type for `furryties-theme`.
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

/// Default bundled FurrytiesOS furry wallpaper installed on live/installed systems.
pub const DEFAULT_WALLPAPER_PATH: &str = "/usr/share/backgrounds/furryties/default.jpg";

/// Default system directory containing bundled FurrytiesOS wallpapers.
pub const DEFAULT_WALLPAPER_DIR: &str = "/usr/share/backgrounds/furryties";

/// Returns true if `path` has a supported wallpaper image extension (`png`, `jpg`, `jpeg`, `webp`).
pub fn is_supported_wallpaper_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or(false)
}

/// Discovers all readable wallpaper images in `dir`, ordering `default.*` first followed by
/// sorted filenames.
pub fn discover_wallpapers(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_wallpaper_ext(p))
        .collect();
    paths.sort_by(|a, b| {
        let a_default = a
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("default"))
            .unwrap_or(false);
        let b_default = b
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("default"))
            .unwrap_or(false);
        b_default.cmp(&a_default).then_with(|| a.cmp(b))
    });
    paths
}

/// Parses the `wallpaper = "..."` key from a lightweight `theme.toml` file.
pub fn parse_theme_toml_wallpaper(content: &str) -> Option<std::path::PathBuf> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            if key.trim() == "wallpaper" {
                let raw = val.trim().trim_matches('"').trim_matches('\'');
                if !raw.is_empty() {
                    return Some(std::path::PathBuf::from(raw));
                }
            }
        }
    }
    None
}

/// Resolves the active wallpaper path from `~/.config/furryties/theme.toml`, falling back to
/// `/usr/share/backgrounds/furryties/default.jpg` (or the first bundled image in the wallpaper dir).
pub fn resolve_default_wallpaper_path() -> Option<std::path::PathBuf> {
    if let Some(cfg_home) = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
    {
        let theme_toml = cfg_home.join("furryties").join("theme.toml");
        if let Ok(raw) = std::fs::read_to_string(&theme_toml) {
            if let Some(wp) = parse_theme_toml_wallpaper(&raw) {
                if wp.is_file() {
                    return Some(wp);
                }
            }
        }
    }

    let default_path = Path::new(DEFAULT_WALLPAPER_PATH);
    if default_path.is_file() {
        return Some(default_path.to_path_buf());
    }

    discover_wallpapers(Path::new(DEFAULT_WALLPAPER_DIR))
        .into_iter()
        .next()
}

/// Derives the default first-boot Matugen HCT palette from the configured/bundled furry wallpaper,
/// falling back gracefully to the curated twilight-slate seed if no image exists on disk.
pub fn theme_from_default_wallpaper(dark_mode: bool) -> ThemeTokens {
    if let Some(wp) = resolve_default_wallpaper_path() {
        if let Ok(tokens) = theme_from_wallpaper(&wp, dark_mode) {
            return tokens;
        }
    }
    theme_from_hex("#4B7399", dark_mode).unwrap_or_else(|_| {
        ThemeScheme::from_seed(Srgb::new(75, 115, 153), dark_mode).to_ipc_tokens(None)
    })
}

/// Convenience helper computing [`LiquidGlassUniforms`] directly from a hex seed.
pub fn glass_uniforms_from_hex(seed_hex: &str, dark_mode: bool) -> Result<LiquidGlassUniforms> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed(srgb, dark_mode);
    Ok(compute_glass_uniforms(&scheme))
}
