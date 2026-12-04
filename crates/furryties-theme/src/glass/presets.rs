//! Curated optical material presets for FurrytiesOS Liquid Glass surfaces.

use serde::{Deserialize, Serialize};

/// Named Liquid Glass material presets selectable via `furryties-settings` or `furryties-ctl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GlassPreset {
    /// Deep smoked obsidian glass with rich Kawase blur and subtle specular rim.
    #[default]
    FrostedObsidian,
    /// Bright crystal glass calibrated for light-mode daylight readability.
    CrystalDaylight,
    /// Minimalist high-translucency clear glass showcasing wallpapers beneath.
    UltraClear,
    /// High-opacity accessible glass minimizing backdrop distraction.
    HighContrast,
    /// Crisp low-latency HUD glass with reduced blur passes for Gaming mode.
    GamingHud,
    /// Heavy frosted glass for distraction-free coding & Dev/AI sessions.
    DeepFocus,
}

impl std::fmt::Display for GlassPreset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FrostedObsidian => write!(f, "frosted-obsidian"),
            Self::CrystalDaylight => write!(f, "crystal-daylight"),
            Self::UltraClear => write!(f, "ultra-clear"),
            Self::HighContrast => write!(f, "high-contrast"),
            Self::GamingHud => write!(f, "gaming-hud"),
            Self::DeepFocus => write!(f, "deep-focus"),
        }
    }
}

impl std::str::FromStr for GlassPreset {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "frosted-obsidian" | "obsidian" | "default" => Ok(Self::FrostedObsidian),
            "crystal-daylight" | "daylight" | "crystal" => Ok(Self::CrystalDaylight),
            "ultra-clear" | "clear" => Ok(Self::UltraClear),
            "high-contrast" | "accessible" => Ok(Self::HighContrast),
            "gaming-hud" | "gaming" => Ok(Self::GamingHud),
            "deep-focus" | "focus" => Ok(Self::DeepFocus),
            other => Err(format!("unknown glass preset '{other}'")),
        }
    }
}

/// Physical optical parameters defining a Liquid Glass surface material.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GlassMaterialProfile {
    pub tint_alpha: f32,
    pub accent_tint_mix: f32,
    pub specular_rim_alpha: f32,
    pub shadow_alpha: f32,
    pub caustic_alpha: f32,
    pub blur_radius: f32,
    pub refraction_ior: f32,
    pub chromatic_offset: f32,
    pub corner_radius: f32,
    pub noise_grain_strength: f32,
    pub backdrop_saturation: f32,
    pub fresnel_power: f32,
    pub kawase_passes: u32,
}

impl GlassPreset {
    /// Returns all supported presets for settings pickers and CLI completions.
    pub const fn all() -> &'static [Self] {
        &[
            Self::FrostedObsidian,
            Self::CrystalDaylight,
            Self::UltraClear,
            Self::HighContrast,
            Self::GamingHud,
            Self::DeepFocus,
        ]
    }

    /// Resolves the physical material profile for this preset and theme polarity.
    pub const fn profile(self, dark_mode: bool) -> GlassMaterialProfile {
        match self {
            Self::FrostedObsidian => GlassMaterialProfile {
                tint_alpha: if dark_mode { 0.64 } else { 0.70 },
                accent_tint_mix: 0.10,
                specular_rim_alpha: 0.28,
                shadow_alpha: 0.45,
                caustic_alpha: 0.16,
                blur_radius: 22.0,
                refraction_ior: 1.50,
                chromatic_offset: 0.0028,
                corner_radius: 20.0,
                noise_grain_strength: 0.015,
                backdrop_saturation: 1.35,
                fresnel_power: 2.8,
                kawase_passes: 4,
            },
            Self::CrystalDaylight => GlassMaterialProfile {
                tint_alpha: if dark_mode { 0.62 } else { 0.76 },
                accent_tint_mix: 0.06,
                specular_rim_alpha: 0.55,
                shadow_alpha: 0.18,
                caustic_alpha: 0.22,
                blur_radius: 18.0,
                refraction_ior: 1.52,
                chromatic_offset: 0.0022,
                corner_radius: 16.0,
                noise_grain_strength: 0.018,
                backdrop_saturation: 1.35,
                fresnel_power: 2.6,
                kawase_passes: 4,
            },
            Self::UltraClear => GlassMaterialProfile {
                tint_alpha: if dark_mode { 0.44 } else { 0.52 },
                accent_tint_mix: 0.05,
                specular_rim_alpha: 0.34,
                shadow_alpha: 0.32,
                caustic_alpha: 0.20,
                blur_radius: 12.0,
                refraction_ior: 1.54,
                chromatic_offset: 0.0034,
                corner_radius: 18.0,
                noise_grain_strength: 0.012,
                backdrop_saturation: 1.42,
                fresnel_power: 2.4,
                kawase_passes: 3,
            },
            Self::HighContrast => GlassMaterialProfile {
                tint_alpha: 0.94,
                accent_tint_mix: 0.03,
                specular_rim_alpha: 0.65,
                shadow_alpha: 0.55,
                caustic_alpha: 0.05,
                blur_radius: 8.0,
                refraction_ior: 1.0,
                chromatic_offset: 0.0,
                corner_radius: 12.0,
                noise_grain_strength: 0.0,
                backdrop_saturation: 1.0,
                fresnel_power: 4.5,
                kawase_passes: 2,
            },
            Self::GamingHud => GlassMaterialProfile {
                tint_alpha: 0.72,
                accent_tint_mix: 0.12,
                specular_rim_alpha: 0.32,
                shadow_alpha: 0.40,
                caustic_alpha: 0.10,
                blur_radius: 10.0,
                refraction_ior: 1.33,
                chromatic_offset: 0.0012,
                corner_radius: 10.0,
                noise_grain_strength: 0.015,
                backdrop_saturation: 1.15,
                fresnel_power: 3.4,
                kawase_passes: 2,
            },
            Self::DeepFocus => GlassMaterialProfile {
                tint_alpha: if dark_mode { 0.82 } else { 0.86 },
                accent_tint_mix: 0.05,
                specular_rim_alpha: 0.18,
                shadow_alpha: 0.50,
                caustic_alpha: 0.08,
                blur_radius: 28.0,
                refraction_ior: 1.45,
                chromatic_offset: 0.0018,
                corner_radius: 14.0,
                noise_grain_strength: 0.045,
                backdrop_saturation: 1.12,
                fresnel_power: 3.2,
                kawase_passes: 5,
            },
        }
    }
}
