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

/// Builds a complete [`ThemeTokens`] bundle by applying a curated built-in Matugen HCT
/// preset seed when available (e.g. `#E8A2B8` for `furryties-03.mp4`), or falling back
/// to extracting the dominant perceptual seed color from the wallpaper media on disk.
pub fn theme_from_wallpaper_with_preset(path: &Path, dark_mode: bool) -> Result<ThemeTokens> {
    if let Some(seed_hex) = preset_seed_for_wallpaper(path) {
        let srgb = Srgb::from_hex(seed_hex)?;
        let scheme = ThemeScheme::from_seed(srgb, dark_mode);
        return Ok(scheme.to_ipc_tokens(Some(path.to_path_buf())));
    }
    theme_from_wallpaper(path, dark_mode)
}

/// Default bundled FurrytiesOS looping video live wallpaper ("Furryties Lulu Pastel")
/// installed on live and installed systems.
pub const DEFAULT_WALLPAPER_PATH: &str = "/usr/share/backgrounds/furryties/furryties-03.mp4";

/// Default bundled poster frame for the primary FurrytiesOS live wallpaper (`furryties-03.mp4`).
pub const DEFAULT_WALLPAPER_POSTER_PATH: &str =
    "/usr/share/backgrounds/furryties/furryties-03-poster.png";

/// Legacy bundled looping live wallpaper path (`default.mp4`), still shipped as a built-in preset.
pub const LEGACY_DEFAULT_WALLPAPER_PATH: &str = "/usr/share/backgrounds/furryties/default.mp4";

/// Legacy bundled poster frame for `default.mp4`.
pub const LEGACY_DEFAULT_WALLPAPER_POSTER_PATH: &str =
    "/usr/share/backgrounds/furryties/default-poster.png";

/// Built-in 24-second looping pastel animated wallpaper ("Furryties Lulu Pastel").
pub const LULU_PASTEL_WALLPAPER_PATH: &str = "/usr/share/backgrounds/furryties/furryties-03.mp4";

/// Frame-0 PNG poster sidecar for `furryties-03.mp4`.
pub const LULU_PASTEL_POSTER_PATH: &str =
    "/usr/share/backgrounds/furryties/furryties-03-poster.png";

/// Human-friendly display name for `furryties-03.mp4`.
pub const LULU_PASTEL_DISPLAY_NAME: &str = "Furryties Lulu Pastel";

/// Curated pastel rose/lavender Matugen HCT seed paired with "Furryties Lulu Pastel".
pub const LULU_PASTEL_SEED_HEX: &str = "#E8A2B8";

/// Fallback static default wallpaper path if the video wallpaper is unavailable.
pub const DEFAULT_STATIC_WALLPAPER_PATH: &str = "/usr/share/backgrounds/furryties/default.jpg";

/// Default system directory containing bundled FurrytiesOS wallpapers.
pub const DEFAULT_WALLPAPER_DIR: &str = "/usr/share/backgrounds/furryties";

/// Metadata for a built-in looping animated (`LIVE`) wallpaper shipped with FurrytiesOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinLiveWallpaper {
    pub id: &'static str,
    pub display_name: &'static str,
    pub file_name: &'static str,
    pub path: &'static str,
    pub poster_file_name: &'static str,
    pub poster_path: &'static str,
    pub seed_hex: Option<&'static str>,
    pub duration_secs: u32,
}

/// Registry of built-in looping video live wallpapers bundled in the ISO and repository assets.
pub const BUILTIN_LIVE_WALLPAPERS: &[BuiltinLiveWallpaper] = &[
    BuiltinLiveWallpaper {
        id: "furryties-03",
        display_name: LULU_PASTEL_DISPLAY_NAME,
        file_name: "furryties-03.mp4",
        path: LULU_PASTEL_WALLPAPER_PATH,
        poster_file_name: "furryties-03-poster.png",
        poster_path: LULU_PASTEL_POSTER_PATH,
        seed_hex: Some(LULU_PASTEL_SEED_HEX),
        duration_secs: 24,
    },
    BuiltinLiveWallpaper {
        id: "default",
        display_name: "Furryties Default Live",
        file_name: "default.mp4",
        path: LEGACY_DEFAULT_WALLPAPER_PATH,
        poster_file_name: "default-poster.png",
        poster_path: LEGACY_DEFAULT_WALLPAPER_POSTER_PATH,
        seed_hex: None,
        duration_secs: 0,
    },
];

/// Looks up a built-in looping animated wallpaper entry by full path or file name.
pub fn builtin_live_wallpaper_for_path(path: &Path) -> Option<&'static BuiltinLiveWallpaper> {
    let fname = path.file_name().and_then(|n| n.to_str())?;
    BUILTIN_LIVE_WALLPAPERS
        .iter()
        .find(|entry| path == Path::new(entry.path) || entry.file_name.eq_ignore_ascii_case(fname))
}

/// Returns true if `path` refers to one of FurrytiesOS's built-in looping animated wallpapers.
pub fn is_builtin_live_wallpaper(path: &Path) -> bool {
    builtin_live_wallpaper_for_path(path).is_some()
}

/// Returns the curated Matugen HCT seed hex paired with a built-in wallpaper, if defined.
pub fn preset_seed_for_wallpaper(path: &Path) -> Option<&'static str> {
    builtin_live_wallpaper_for_path(path).and_then(|entry| entry.seed_hex)
}

/// Resolves an existing bundled poster fallback for a built-in live wallpaper by checking
/// the sibling poster first, then the installed system poster path, then `assets/wallpapers/`.
pub fn resolve_builtin_poster_fallback(video_path: &Path) -> Option<std::path::PathBuf> {
    let sibling = sibling_poster_path(video_path);
    if sibling.is_file() && std::fs::metadata(&sibling).map(|m| m.len() > 0).unwrap_or(false) {
        return Some(sibling);
    }
    let builtin = builtin_live_wallpaper_for_path(video_path)?;
    for candidate in [
        std::path::PathBuf::from(builtin.poster_path),
        std::path::PathBuf::from("assets/wallpapers").join(builtin.poster_file_name),
    ] {
        if candidate.is_file()
            && std::fs::metadata(&candidate)
                .map(|m| m.len() > 0)
                .unwrap_or(false)
        {
            return Some(candidate);
        }
    }
    None
}

/// Parsed subset of `~/.config/furryties/theme.toml` controlling static & live video wallpapers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeTomlConfig {
    pub wallpaper: Option<std::path::PathBuf>,
    pub wallpaper_mode: String,
    pub loop_video: bool,
    pub video_fps: u32,
}

impl Default for ThemeTomlConfig {
    fn default() -> Self {
        Self {
            wallpaper: Some(std::path::PathBuf::from(DEFAULT_WALLPAPER_PATH)),
            wallpaper_mode: "video".to_string(),
            loop_video: true,
            video_fps: 30,
        }
    }
}

/// Returns true if `path` has a supported static wallpaper image extension (`png`, `jpg`, `jpeg`, `webp`).
pub fn is_image_wallpaper_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or(false)
}

/// Returns true if `path` has a supported live video wallpaper extension
/// (`mp4`, `webm`, `mkv`, `mov`, `avi`, `gif`).
pub fn is_video_wallpaper_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "webm" | "mkv" | "mov" | "avi" | "gif"
            )
        })
        .unwrap_or(false)
}

/// Returns true if `path` is a supported wallpaper image or video file.
pub fn is_supported_wallpaper_ext(path: &Path) -> bool {
    is_image_wallpaper_ext(path) || is_video_wallpaper_ext(path)
}

/// Returns true if `path` is an internal generated video poster sidecar (`*-poster.png`)
/// that should be excluded from user-facing wallpaper gallery listings.
pub fn is_poster_sidecar(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| name.to_ascii_lowercase().ends_with("-poster.png"))
        .unwrap_or(false)
}

/// Returns the expected sibling poster image path (`<stem>-poster.png`) for a video wallpaper.
pub fn sibling_poster_path(video_path: &Path) -> std::path::PathBuf {
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("wallpaper");
    video_path.with_file_name(format!("{stem}-poster.png"))
}

/// Returns the user-writable cache poster path for runtime-extracted video frames.
fn cached_poster_path(video_path: &Path) -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("wallpaper");
    let size_hint = std::fs::metadata(video_path).map(|m| m.len()).unwrap_or(0);
    base.join("furryties")
        .join("posters")
        .join(format!("{stem}-{size_hint}-poster.png"))
}

/// Resolves an existing sibling poster (`default-poster.png`) or extracts a representative frame
/// from a video wallpaper via `ffmpeg -vframes 1` into a writable cache path for instantaneous
/// thumbnails and Matugen HCT color palette extraction.
pub fn resolve_or_extract_video_poster(video_path: &Path) -> Result<std::path::PathBuf> {
    let sibling = sibling_poster_path(video_path);
    if sibling.is_file() && std::fs::metadata(&sibling).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(sibling);
    }

    if !video_path.is_file() {
        return Err(ThemeError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("video wallpaper not found: {}", video_path.display()),
        )));
    }

    if let Some(builtin_poster) = resolve_builtin_poster_fallback(video_path) {
        return Ok(builtin_poster);
    }

    let mut cached = cached_poster_path(video_path);
    if cached.is_file() && std::fs::metadata(&cached).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(cached);
    }

    if let Some(parent) = cached.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            let fallback_dir = std::env::temp_dir().join("furryties").join("posters");
            std::fs::create_dir_all(&fallback_dir)?;
            let name = cached
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_else(|| "wallpaper-poster.png".into());
            cached = fallback_dir.join(name);
            if cached.is_file() && std::fs::metadata(&cached).map(|m| m.len() > 0).unwrap_or(false)
            {
                return Ok(cached);
            }
        }
    }

    let run_extract = |seek: Option<&str>| -> std::io::Result<bool> {
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.args(["-loglevel", "error", "-y"]);
        if let Some(ts) = seek {
            cmd.args(["-ss", ts]);
        }
        cmd.arg("-i")
            .arg(video_path)
            .args(["-vframes", "1"])
            .arg(&cached)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let status = cmd.status()?;
        Ok(status.success()
            && cached.is_file()
            && std::fs::metadata(&cached).map(|m| m.len() > 0).unwrap_or(false))
    };

    if run_extract(Some("00:00:01")).unwrap_or(false) || run_extract(None).unwrap_or(false) {
        return Ok(cached);
    }

    Err(ThemeError::Io(std::io::Error::new(
        std::io::ErrorKind::Other,
        format!(
            "failed to extract poster frame from video wallpaper {}",
            video_path.display()
        ),
    )))
}

/// Discovers all readable wallpaper videos and images in `dir`, excluding internal
/// `*-poster.png` sidecars and ordering `default.*` (preferring video) first.
pub fn discover_wallpapers(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_wallpaper_ext(p) && !is_poster_sidecar(p))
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
        let a_video = is_video_wallpaper_ext(a);
        let b_video = is_video_wallpaper_ext(b);
        b_default
            .cmp(&a_default)
            .then_with(|| b_video.cmp(&a_video))
            .then_with(|| a.cmp(b))
    });
    paths
}

/// Parses wallpaper and live-video configuration keys from a `theme.toml` file.
pub fn parse_theme_toml_config(content: &str) -> ThemeTomlConfig {
    let mut cfg = ThemeTomlConfig {
        wallpaper: None,
        ..ThemeTomlConfig::default()
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            let k = key.trim();
            let raw = val.trim().trim_matches('"').trim_matches('\'');
            match k {
                "wallpaper" if !raw.is_empty() => {
                    cfg.wallpaper = Some(std::path::PathBuf::from(raw));
                }
                "wallpaper_mode" if !raw.is_empty() => {
                    cfg.wallpaper_mode = raw.to_ascii_lowercase();
                }
                "loop_video" => {
                    if let Ok(b) = raw.parse::<bool>() {
                        cfg.loop_video = b;
                    }
                }
                "video_fps" => {
                    if let Ok(fps) = raw.parse::<u32>() {
                        cfg.video_fps = fps.clamp(1, 60);
                    }
                }
                _ => {}
            }
        }
    }
    cfg
}

/// Parses the `wallpaper = "..."` key from a lightweight `theme.toml` file.
pub fn parse_theme_toml_wallpaper(content: &str) -> Option<std::path::PathBuf> {
    parse_theme_toml_config(content).wallpaper
}

/// Resolves the active wallpaper path from `~/.config/furryties/theme.toml`, falling back to
/// `FURRYTIES_DEFAULT_WALLPAPER`, `/usr/share/backgrounds/furryties/furryties-03.mp4`,
/// `/usr/share/backgrounds/furryties/default.mp4`, `/usr/share/backgrounds/furryties/default.jpg`,
/// or the first bundled wallpaper in the system wallpaper directory.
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

    if let Ok(env_wp) = std::env::var("FURRYTIES_DEFAULT_WALLPAPER") {
        let p = std::path::PathBuf::from(env_wp);
        if p.is_file() {
            return Some(p);
        }
    }

    for candidate in [
        DEFAULT_WALLPAPER_PATH,
        LEGACY_DEFAULT_WALLPAPER_PATH,
        DEFAULT_STATIC_WALLPAPER_PATH,
    ] {
        let p = Path::new(candidate);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }

    discover_wallpapers(Path::new(DEFAULT_WALLPAPER_DIR))
        .into_iter()
        .next()
}

/// Derives the default first-boot Matugen HCT palette from the configured/bundled wallpaper
/// (preferring curated built-in HCT presets such as `#E8A2B8` for `furryties-03.mp4`),
/// falling back gracefully to the Lulu Pastel seed `#E8A2B8` if no media exists on disk.
pub fn theme_from_default_wallpaper(dark_mode: bool) -> ThemeTokens {
    if let Some(wp) = resolve_default_wallpaper_path() {
        if let Ok(tokens) = theme_from_wallpaper_with_preset(&wp, dark_mode) {
            return tokens;
        }
    }
    theme_from_hex(LULU_PASTEL_SEED_HEX, dark_mode).unwrap_or_else(|_| {
        ThemeScheme::from_seed(Srgb::new(0xE8, 0xA2, 0xB8), dark_mode).to_ipc_tokens(None)
    })
}

/// Convenience helper computing [`LiquidGlassUniforms`] directly from a hex seed.
pub fn glass_uniforms_from_hex(seed_hex: &str, dark_mode: bool) -> Result<LiquidGlassUniforms> {
    let srgb = Srgb::from_hex(seed_hex)?;
    let scheme = ThemeScheme::from_seed(srgb, dark_mode);
    Ok(compute_glass_uniforms(&scheme))
}

#[cfg(test)]
mod video_wallpaper_theme_tests {
    use super::*;

    #[test]
    fn recognizes_video_and_image_wallpaper_extensions() {
        assert!(is_video_wallpaper_ext(Path::new("default.mp4")));
        assert!(is_video_wallpaper_ext(Path::new("loop.WEBM")));
        assert!(is_video_wallpaper_ext(Path::new("clip.mkv")));
        assert!(is_video_wallpaper_ext(Path::new("anim.gif")));
        assert!(!is_video_wallpaper_ext(Path::new("default.jpg")));
        assert!(is_image_wallpaper_ext(Path::new("default.jpg")));
        assert!(is_supported_wallpaper_ext(Path::new("default.mp4")));
        assert!(is_poster_sidecar(Path::new("default-poster.png")));
        assert!(!is_poster_sidecar(Path::new("default.png")));
    }

    #[test]
    fn parses_theme_toml_video_settings() {
        let toml = r#"
# comment
wallpaper = "/usr/share/backgrounds/furryties/default.mp4"
wallpaper_mode = "video"
loop_video = true
video_fps = 24
"#;
        let parsed = parse_theme_toml_config(toml);
        assert_eq!(
            parsed.wallpaper,
            Some(std::path::PathBuf::from(
                "/usr/share/backgrounds/furryties/default.mp4"
            ))
        );
        assert_eq!(parsed.wallpaper_mode, "video");
        assert!(parsed.loop_video);
        assert_eq!(parsed.video_fps, 24);
    }

    #[test]
    fn resolves_sibling_poster_and_rejects_missing_video_gracefully() {
        let poster = sibling_poster_path(Path::new("/usr/share/backgrounds/furryties/default.mp4"));
        assert_eq!(
            poster,
            std::path::PathBuf::from("/usr/share/backgrounds/furryties/default-poster.png")
        );
        assert!(resolve_or_extract_video_poster(Path::new("/nonexistent/missing.mp4")).is_err());
    }

    #[test]
    fn registers_lulu_pastel_live_wallpaper_with_poster_and_pastel_hct_seed() {
        let lulu_path = Path::new(LULU_PASTEL_WALLPAPER_PATH);
        assert_eq!(DEFAULT_WALLPAPER_PATH, LULU_PASTEL_WALLPAPER_PATH);
        assert_eq!(DEFAULT_WALLPAPER_POSTER_PATH, LULU_PASTEL_POSTER_PATH);
        assert!(is_video_wallpaper_ext(lulu_path));
        assert!(is_builtin_live_wallpaper(lulu_path));
        assert!(is_builtin_live_wallpaper(Path::new(DEFAULT_WALLPAPER_PATH)));
        assert!(is_builtin_live_wallpaper(Path::new(
            LEGACY_DEFAULT_WALLPAPER_PATH
        )));

        let entry = builtin_live_wallpaper_for_path(lulu_path).expect("lulu pastel registered");
        assert_eq!(entry.display_name, "Furryties Lulu Pastel");
        assert_eq!(entry.poster_path, LULU_PASTEL_POSTER_PATH);
        assert_eq!(entry.duration_secs, 24);
        assert_eq!(preset_seed_for_wallpaper(lulu_path), Some("#E8A2B8"));
        assert_eq!(
            sibling_poster_path(lulu_path),
            std::path::PathBuf::from(LULU_PASTEL_POSTER_PATH)
        );

        let tokens = theme_from_wallpaper_with_preset(lulu_path, true)
            .expect("preset theme tokens generated");
        assert_eq!(tokens.seed_hex, "#E8A2B8");
        assert_eq!(tokens.wallpaper.as_deref(), Some(lulu_path));
    }
}

