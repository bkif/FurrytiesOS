//! Live Liquid Glass shader parameter tuner (`GlassTuner`) with named optical presets,
//! undo/redo stack, live `GlassParamsUpdate` emission, and real-time Matugen HCT preview
//! integration via `furryties-theme`.

use crate::schema::{AppearanceSettings, ContrastSetting, ThemeVariantSetting};
use furryties_ipc::app_types::GlassParamsUpdate;
use furryties_ipc::types::{LiquidGlassUniforms, ThemeTokens};
use furryties_theme::glass::GlassPreset;
use furryties_theme::palette::{ContrastLevel, SchemeVariant};
use furryties_theme::theme_from_hex_configured;
use serde::{Deserialize, Serialize};

/// Named Liquid Glass material preset with human-readable metadata for `furryties-settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TunerPresetInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub blur_radius: f32,
    pub refraction_ior: f32,
    pub chromatic_offset: f32,
    pub tint_alpha: f32,
    pub corner_radius: f32,
    pub rim_intensity: f32,
    pub noise_grain: f32,
}

impl TunerPresetInfo {
    pub fn to_patch(&self) -> GlassParamsUpdate {
        GlassParamsUpdate {
            blur_radius: Some(self.blur_radius),
            refraction_ior: Some(self.refraction_ior),
            chromatic_offset: Some(self.chromatic_offset),
            tint_alpha: Some(self.tint_alpha),
            corner_radius: Some(self.corner_radius),
            rim_intensity: Some(self.rim_intensity),
            noise_grain: Some(self.noise_grain),
        }
    }
}

/// Snapshot stored in the tuner's undo/redo history stack.
#[derive(Debug, Clone, PartialEq)]
pub struct GlassSnapshot {
    pub uniforms: LiquidGlassUniforms,
    pub noise_grain: f32,
    pub seed_hex: String,
    pub dark_mode: bool,
}

/// Interactive Liquid Glass & Matugen HCT live tuner.
#[derive(Debug, Clone)]
pub struct GlassTuner {
    pub active_preset: String,
    pub undo_stack: Vec<GlassSnapshot>,
    pub redo_stack: Vec<GlassSnapshot>,
    pub max_history: usize,
}

impl Default for GlassTuner {
    fn default() -> Self {
        Self {
            active_preset: "frosted-obsidian".to_string(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_history: 32,
        }
    }
}

impl GlassTuner {
    /// Returns all curated Liquid Glass material presets.
    pub fn presets() -> Vec<TunerPresetInfo> {
        vec![
            TunerPresetInfo {
                id: "frosted-obsidian".into(),
                label: "Frosted Obsidian".into(),
                description: "Balanced dark obsidian frost with crisp specular rim and gentle refraction.".into(),
                blur_radius: 22.0,
                refraction_ior: 1.45,
                chromatic_offset: 0.004,
                tint_alpha: 0.62,
                corner_radius: 18.0,
                rim_intensity: 0.34,
                noise_grain: 0.025,
            },
            TunerPresetInfo {
                id: "crystal-daylight".into(),
                label: "Crystal Daylight".into(),
                description: "Bright refractive optical glass calibrated for daylight clarity.".into(),
                blur_radius: 18.0,
                refraction_ior: 1.52,
                chromatic_offset: 0.006,
                tint_alpha: 0.56,
                corner_radius: 20.0,
                rim_intensity: 0.48,
                noise_grain: 0.015,
            },
            TunerPresetInfo {
                id: "ultra-clear".into(),
                label: "Ultra Clear".into(),
                description: "Minimal tint translucency showcasing dynamic wallpaper hues underneath.".into(),
                blur_radius: 12.0,
                refraction_ior: 1.60,
                chromatic_offset: 0.008,
                tint_alpha: 0.32,
                corner_radius: 22.0,
                rim_intensity: 0.52,
                noise_grain: 0.010,
            },
            TunerPresetInfo {
                id: "deep-focus".into(),
                label: "Deep Focus".into(),
                description: "Heavy Kawase frosted glass minimizing visual distraction while coding.".into(),
                blur_radius: 36.0,
                refraction_ior: 1.25,
                chromatic_offset: 0.002,
                tint_alpha: 0.78,
                corner_radius: 14.0,
                rim_intensity: 0.22,
                noise_grain: 0.032,
            },
            TunerPresetInfo {
                id: "gaming-hud".into(),
                label: "Gaming HUD".into(),
                description: "Low-cost sharp glass with reduced blur overhead for high-Hz displays.".into(),
                blur_radius: 8.0,
                refraction_ior: 1.10,
                chromatic_offset: 0.0,
                tint_alpha: 0.72,
                corner_radius: 10.0,
                rim_intensity: 0.28,
                noise_grain: 0.0,
            },
            TunerPresetInfo {
                id: "high-contrast".into(),
                label: "High Contrast".into(),
                description: "WCAG AAA accessible opaque glass with strong rim separation.".into(),
                blur_radius: 16.0,
                refraction_ior: 1.0,
                chromatic_offset: 0.0,
                tint_alpha: 0.92,
                corner_radius: 12.0,
                rim_intensity: 0.75,
                noise_grain: 0.0,
            },
        ]
    }

    fn push_history(&mut self, appearance: &AppearanceSettings) {
        self.undo_stack.push(GlassSnapshot {
            uniforms: appearance.glass,
            noise_grain: appearance.glass_noise_grain,
            seed_hex: appearance.seed_hex.clone(),
            dark_mode: appearance.dark_mode,
        });
        if self.undo_stack.len() > self.max_history {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Applies a named preset onto `appearance`, records undo history, and emits an IPC patch.
    pub fn apply_preset(
        &mut self,
        preset_id: &str,
        appearance: &mut AppearanceSettings,
    ) -> Option<GlassParamsUpdate> {
        let needle = preset_id.trim().to_ascii_lowercase();
        let preset = Self::presets().into_iter().find(|p| {
            p.id == needle
                || p.label.to_ascii_lowercase() == needle
                || p.id.starts_with(&needle)
        })?;
        self.push_history(appearance);
        let patch = preset.to_patch();
        appearance.apply_glass_patch(&patch);
        self.active_preset = preset.id;
        Some(patch)
    }

    /// Applies a granular live slider update, recording undo state and emitting an IPC patch.
    pub fn apply_update(
        &mut self,
        patch: GlassParamsUpdate,
        appearance: &mut AppearanceSettings,
    ) -> GlassParamsUpdate {
        self.push_history(appearance);
        appearance.apply_glass_patch(&patch);
        self.active_preset = "custom".to_string();
        patch
    }

    /// Reverts the last glass/theme tweak, returning an IPC patch for live compositor update.
    pub fn undo(&mut self, appearance: &mut AppearanceSettings) -> Option<GlassParamsUpdate> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(GlassSnapshot {
            uniforms: appearance.glass,
            noise_grain: appearance.glass_noise_grain,
            seed_hex: appearance.seed_hex.clone(),
            dark_mode: appearance.dark_mode,
        });
        appearance.glass = prev.uniforms;
        appearance.glass_noise_grain = prev.noise_grain;
        appearance.seed_hex = prev.seed_hex;
        appearance.dark_mode = prev.dark_mode;
        Some(Self::patch_from_appearance(appearance))
    }

    /// Re-applies a previously undone tweak.
    pub fn redo(&mut self, appearance: &mut AppearanceSettings) -> Option<GlassParamsUpdate> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(GlassSnapshot {
            uniforms: appearance.glass,
            noise_grain: appearance.glass_noise_grain,
            seed_hex: appearance.seed_hex.clone(),
            dark_mode: appearance.dark_mode,
        });
        appearance.glass = next.uniforms;
        appearance.glass_noise_grain = next.noise_grain;
        appearance.seed_hex = next.seed_hex;
        appearance.dark_mode = next.dark_mode;
        Some(Self::patch_from_appearance(appearance))
    }

    /// Synthesizes live [`ThemeTokens`] via `furryties-theme` Matugen HCT engine, overlaying
    /// the user's current custom Liquid Glass uniforms on top.
    pub fn synthesize_live_theme(&self, appearance: &AppearanceSettings) -> ThemeTokens {
        let variant = match appearance.scheme_variant {
            ThemeVariantSetting::TonalSpot => SchemeVariant::TonalSpot,
            ThemeVariantSetting::Vibrant => SchemeVariant::Vibrant,
            ThemeVariantSetting::Expressive => SchemeVariant::Expressive,
            ThemeVariantSetting::Neutral => SchemeVariant::Monochrome,
            ThemeVariantSetting::Monochrome => SchemeVariant::Monochrome,
            ThemeVariantSetting::Fidelity => SchemeVariant::Fidelity,
            ThemeVariantSetting::Content => SchemeVariant::Content,
        };
        let contrast = match appearance.contrast {
            ContrastSetting::Standard => ContrastLevel::Standard,
            ContrastSetting::Medium => ContrastLevel::Medium,
            ContrastSetting::High => ContrastLevel::High,
        };
        let preset = self
            .active_preset
            .parse::<GlassPreset>()
            .unwrap_or(GlassPreset::FrostedObsidian);

        let mut tokens = theme_from_hex_configured(
            &appearance.seed_hex,
            appearance.dark_mode,
            variant,
            contrast,
            preset,
        )
        .unwrap_or_default();

        // Preserve live interactive glass tuning overrides
        tokens.glass = appearance.glass;
        tokens.wallpaper = appearance.wallpaper.clone();
        tokens
    }

    pub fn patch_from_appearance(appearance: &AppearanceSettings) -> GlassParamsUpdate {
        GlassParamsUpdate {
            blur_radius: Some(appearance.glass.blur_radius),
            refraction_ior: Some(appearance.glass.refraction_ior),
            chromatic_offset: Some(appearance.glass.chromatic_offset),
            tint_alpha: Some(appearance.glass.tint_rgba[3]),
            corner_radius: Some(appearance.glass.corner_radius),
            rim_intensity: Some(appearance.glass.specular_rim_rgba[3]),
            noise_grain: Some(appearance.glass_noise_grain),
        }
    }
}
