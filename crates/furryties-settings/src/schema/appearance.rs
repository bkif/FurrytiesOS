//! Appearance, Matugen HCT theme, typography, and Liquid Glass settings schema.

use furryties_ipc::app_types::{GlassParamsUpdate, SettingValue};
use furryties_ipc::types::LiquidGlassUniforms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Named Material You / Matugen tonal scheme variant stored in user settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeVariantSetting {
    #[default]
    TonalSpot,
    Vibrant,
    Expressive,
    Neutral,
    Monochrome,
    Fidelity,
    Content,
}

impl ThemeVariantSetting {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TonalSpot => "tonal-spot",
            Self::Vibrant => "vibrant",
            Self::Expressive => "expressive",
            Self::Neutral => "neutral",
            Self::Monochrome => "monochrome",
            Self::Fidelity => "fidelity",
            Self::Content => "content",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "vibrant" => Self::Vibrant,
            "expressive" => Self::Expressive,
            "neutral" => Self::Neutral,
            "monochrome" => Self::Monochrome,
            "fidelity" => Self::Fidelity,
            "content" => Self::Content,
            _ => Self::TonalSpot,
        }
    }
}

/// Contrast preference mapped onto `furryties_theme::palette::ContrastLevel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ContrastSetting {
    #[default]
    Standard,
    Medium,
    High,
}

impl ContrastSetting {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "medium" => Self::Medium,
            "high" => Self::High,
            _ => Self::Standard,
        }
    }
}

fn default_wallpaper_dir() -> PathBuf {
    PathBuf::from(furryties_theme::DEFAULT_WALLPAPER_DIR)
}

fn default_wallpaper_mode() -> String {
    "video".to_string()
}

fn default_loop_video() -> bool {
    true
}

fn default_video_fps() -> u32 {
    30
}

/// Curated built-in wallpaper and optional Matugen HCT theme seed preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltinWallpaperPreset {
    pub id: String,
    pub display_name: String,
    pub path: PathBuf,
    pub poster_path: PathBuf,
    pub seed_hex: Option<String>,
    pub is_live: bool,
    pub duration_secs: u32,
}

/// Returns FurrytiesOS's curated built-in live wallpaper presets (`default.mp4` and
/// `"Furryties Lulu Pastel"` / `furryties-03.mp4` paired with pastel rose/lavender `#E8A2B8`).
pub fn builtin_wallpaper_presets() -> Vec<BuiltinWallpaperPreset> {
    furryties_theme::BUILTIN_LIVE_WALLPAPERS
        .iter()
        .map(|entry| BuiltinWallpaperPreset {
            id: entry.id.to_string(),
            display_name: entry.display_name.to_string(),
            path: PathBuf::from(entry.path),
            poster_path: PathBuf::from(entry.poster_path),
            seed_hex: entry.seed_hex.map(str::to_string),
            is_live: true,
            duration_secs: entry.duration_secs,
        })
        .collect()
}

/// Looks up a curated built-in wallpaper preset matching `path` by full path or file name.
pub fn preset_for_wallpaper_path(path: &std::path::Path) -> Option<BuiltinWallpaperPreset> {
    let entry = furryties_theme::builtin_live_wallpaper_for_path(path)?;
    Some(BuiltinWallpaperPreset {
        id: entry.id.to_string(),
        display_name: entry.display_name.to_string(),
        path: PathBuf::from(entry.path),
        poster_path: PathBuf::from(entry.poster_path),
        seed_hex: entry.seed_hex.map(str::to_string),
        is_live: true,
        duration_secs: entry.duration_secs,
    })
}

/// Complete Appearance & Liquid Glass settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    pub dark_mode: bool,
    pub seed_hex: String,
    pub scheme_variant: ThemeVariantSetting,
    pub contrast: ContrastSetting,
    pub wallpaper: Option<PathBuf>,
    #[serde(default = "default_wallpaper_dir")]
    pub wallpaper_dir: PathBuf,
    #[serde(default = "default_wallpaper_mode")]
    pub wallpaper_mode: String,
    #[serde(default = "default_loop_video")]
    pub loop_video: bool,
    #[serde(default = "default_video_fps")]
    pub video_fps: u32,
    pub extract_seed_from_wallpaper: bool,
    pub ui_font_family: String,
    pub mono_font_family: String,
    pub ui_font_size_pt: f32,
    pub mono_font_size_pt: f32,
    pub cursor_theme: String,
    pub cursor_size_px: u16,
    pub animation_scale: f32,
    pub reduced_motion: bool,
    pub glass: LiquidGlassUniforms,
    pub glass_noise_grain: f32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            seed_hex: "#6750A4".to_string(),
            scheme_variant: ThemeVariantSetting::TonalSpot,
            contrast: ContrastSetting::Standard,
            wallpaper: Some(PathBuf::from(furryties_theme::DEFAULT_WALLPAPER_PATH)),
            wallpaper_dir: default_wallpaper_dir(),
            wallpaper_mode: default_wallpaper_mode(),
            loop_video: default_loop_video(),
            video_fps: default_video_fps(),
            extract_seed_from_wallpaper: true,
            ui_font_family: "Plus Jakarta Sans".to_string(),
            mono_font_family: "JetBrains Mono".to_string(),
            ui_font_size_pt: 11.0,
            mono_font_size_pt: 10.5,
            cursor_theme: "FurrytiesGlass-Dark".to_string(),
            cursor_size_px: 24,
            animation_scale: 1.0,
            reduced_motion: false,
            glass: LiquidGlassUniforms::default(),
            glass_noise_grain: 0.025,
        }
    }
}

impl AppearanceSettings {
    /// Clamps every numeric setting into physically safe bounds and validates hex color format.
    pub fn sanitize(&mut self) {
        if !is_valid_hex(&self.seed_hex) {
            self.seed_hex = "#6750A4".to_string();
        }
        self.ui_font_size_pt = self.ui_font_size_pt.clamp(8.0, 24.0);
        self.mono_font_size_pt = self.mono_font_size_pt.clamp(8.0, 24.0);
        self.cursor_size_px = self.cursor_size_px.clamp(16, 64);
        self.animation_scale = if self.reduced_motion {
            0.0
        } else {
            self.animation_scale.clamp(0.0, 2.0)
        };
        self.glass.blur_radius = self.glass.blur_radius.clamp(0.0, 64.0);
        self.glass.refraction_ior = self.glass.refraction_ior.clamp(1.0, 2.2);
        self.glass.chromatic_offset = self.glass.chromatic_offset.clamp(0.0, 0.03);
        self.glass.tint_rgba[3] = self.glass.tint_rgba[3].clamp(0.15, 0.95);
        self.glass.corner_radius = self.glass.corner_radius.clamp(0.0, 48.0);
        self.glass.specular_rim_rgba[3] = self.glass.specular_rim_rgba[3].clamp(0.0, 1.0);
        self.glass_noise_grain = self.glass_noise_grain.clamp(0.0, 0.15);
        self.video_fps = self.video_fps.clamp(1, 60);
        if self.wallpaper_mode != "video" && self.wallpaper_mode != "image" {
            self.wallpaper_mode = "video".to_string();
        }
    }

    pub fn apply_glass_patch(&mut self, patch: &GlassParamsUpdate) {
        patch.apply_to(&mut self.glass);
        if let Some(grain) = patch.noise_grain {
            self.glass_noise_grain = grain.clamp(0.0, 0.15);
        }
    }

    /// Updates active wallpaper path, media mode (`video` vs `image`), and applies any curated
    /// built-in Matugen HCT seed preset (such as `#E8A2B8` for `furryties-03.mp4`) when seed
    /// synchronization is enabled.
    pub fn apply_wallpaper_selection(&mut self, path: impl AsRef<std::path::Path>) {
        let wp = path.as_ref().to_path_buf();
        self.wallpaper_mode = if furryties_theme::is_video_wallpaper_ext(&wp) {
            "video".to_string()
        } else {
            "image".to_string()
        };
        if self.extract_seed_from_wallpaper {
            if let Some(preset_seed) = furryties_theme::preset_seed_for_wallpaper(&wp) {
                self.seed_hex = preset_seed.to_string();
            }
        }
        self.wallpaper = Some(wp);
        self.sanitize();
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert("dark_mode".into(), SettingValue::Bool(self.dark_mode));
        m.insert("seed_hex".into(), SettingValue::Text(self.seed_hex.clone()));
        m.insert(
            "scheme_variant".into(),
            SettingValue::Text(self.scheme_variant.as_str().into()),
        );
        m.insert(
            "contrast".into(),
            SettingValue::Text(self.contrast.as_str().into()),
        );
        m.insert(
            "extract_seed_from_wallpaper".into(),
            SettingValue::Bool(self.extract_seed_from_wallpaper),
        );
        if let Some(ref wp) = self.wallpaper {
            m.insert(
                "wallpaper".into(),
                SettingValue::Text(wp.display().to_string()),
            );
        }
        m.insert(
            "wallpaper_dir".into(),
            SettingValue::Text(self.wallpaper_dir.display().to_string()),
        );
        m.insert(
            "wallpaper_mode".into(),
            SettingValue::Text(self.wallpaper_mode.clone()),
        );
        m.insert("loop_video".into(), SettingValue::Bool(self.loop_video));
        m.insert("video_fps".into(), SettingValue::Int(self.video_fps as i64));
        m.insert(
            "ui_font_family".into(),
            SettingValue::Text(self.ui_font_family.clone()),
        );
        m.insert(
            "mono_font_family".into(),
            SettingValue::Text(self.mono_font_family.clone()),
        );
        m.insert(
            "ui_font_size_pt".into(),
            SettingValue::Float(self.ui_font_size_pt as f64),
        );
        m.insert(
            "mono_font_size_pt".into(),
            SettingValue::Float(self.mono_font_size_pt as f64),
        );
        m.insert(
            "animation_scale".into(),
            SettingValue::Float(self.animation_scale as f64),
        );
        m.insert(
            "reduced_motion".into(),
            SettingValue::Bool(self.reduced_motion),
        );
        m.insert(
            "glass_blur_radius".into(),
            SettingValue::Float(self.glass.blur_radius as f64),
        );
        m.insert(
            "glass_refraction_ior".into(),
            SettingValue::Float(self.glass.refraction_ior as f64),
        );
        m.insert(
            "glass_chromatic_offset".into(),
            SettingValue::Float(self.glass.chromatic_offset as f64),
        );
        m.insert(
            "glass_tint_alpha".into(),
            SettingValue::Float(self.glass.tint_rgba[3] as f64),
        );
        m.insert(
            "glass_corner_radius".into(),
            SettingValue::Float(self.glass.corner_radius as f64),
        );
        m.insert(
            "glass_rim_intensity".into(),
            SettingValue::Float(self.glass.specular_rim_rgba[3] as f64),
        );
        m.insert(
            "glass_noise_grain".into(),
            SettingValue::Float(self.glass_noise_grain as f64),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("dark_mode", SettingValue::Bool(b)) => self.dark_mode = *b,
                ("seed_hex", SettingValue::Text(s)) if is_valid_hex(s) => {
                    self.seed_hex = s.to_ascii_uppercase();
                }
                ("scheme_variant", SettingValue::Text(s)) => {
                    self.scheme_variant = ThemeVariantSetting::from_str_lossy(s);
                }
                ("contrast", SettingValue::Text(s)) => {
                    self.contrast = ContrastSetting::from_str_lossy(s);
                }
                ("extract_seed_from_wallpaper", SettingValue::Bool(b)) => {
                    self.extract_seed_from_wallpaper = *b;
                }
                ("wallpaper", SettingValue::Text(s)) if !s.trim().is_empty() => {
                    let wp = PathBuf::from(s.trim());
                    self.wallpaper = Some(wp.clone());
                    if !values.contains_key("wallpaper_mode") {
                        self.wallpaper_mode = if furryties_theme::is_video_wallpaper_ext(&wp) {
                            "video".to_string()
                        } else {
                            "image".to_string()
                        };
                    }
                    if !values.contains_key("seed_hex") && self.extract_seed_from_wallpaper {
                        if let Some(preset_seed) = furryties_theme::preset_seed_for_wallpaper(&wp) {
                            self.seed_hex = preset_seed.to_string();
                        }
                    }
                }
                ("wallpaper_dir", SettingValue::Text(s)) if !s.trim().is_empty() => {
                    self.wallpaper_dir = PathBuf::from(s.trim());
                }
                ("wallpaper_mode", SettingValue::Text(s)) if !s.trim().is_empty() => {
                    self.wallpaper_mode = s.trim().to_ascii_lowercase();
                }
                ("loop_video", SettingValue::Bool(b)) => self.loop_video = *b,
                ("video_fps", SettingValue::Int(fps)) => self.video_fps = (*fps).clamp(1, 60) as u32,
                ("ui_font_family", SettingValue::Text(s)) if !s.trim().is_empty() => {
                    self.ui_font_family = s.trim().to_string();
                }
                ("mono_font_family", SettingValue::Text(s)) if !s.trim().is_empty() => {
                    self.mono_font_family = s.trim().to_string();
                }
                ("ui_font_size_pt", SettingValue::Float(f)) => self.ui_font_size_pt = *f as f32,
                ("mono_font_size_pt", SettingValue::Float(f)) => self.mono_font_size_pt = *f as f32,
                ("animation_scale", SettingValue::Float(f)) => self.animation_scale = *f as f32,
                ("reduced_motion", SettingValue::Bool(b)) => self.reduced_motion = *b,
                ("glass_blur_radius", SettingValue::Float(f)) => self.glass.blur_radius = *f as f32,
                ("glass_refraction_ior", SettingValue::Float(f)) => {
                    self.glass.refraction_ior = *f as f32;
                }
                ("glass_chromatic_offset", SettingValue::Float(f)) => {
                    self.glass.chromatic_offset = *f as f32;
                }
                ("glass_tint_alpha", SettingValue::Float(f)) => self.glass.tint_rgba[3] = *f as f32,
                ("glass_corner_radius", SettingValue::Float(f)) => {
                    self.glass.corner_radius = *f as f32;
                }
                ("glass_rim_intensity", SettingValue::Float(f)) => {
                    self.glass.specular_rim_rgba[3] = *f as f32;
                }
                ("glass_noise_grain", SettingValue::Float(f)) => {
                    self.glass_noise_grain = *f as f32;
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}

pub fn is_valid_hex(s: &str) -> bool {
    let hex = s.trim();
    hex.len() == 7
        && hex.starts_with('#')
        && hex[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
