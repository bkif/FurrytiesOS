//! Full Material Design 3 + FurrytiesOS Dynamic Color Scheme engine.
//!
//! Supports all 7 dynamic scheme variants (`TonalSpot`, `Vibrant`, `Expressive`,
//! `Fidelity`, `Monochrome`, `Content`, `Rainbow`), 3 WCAG contrast levels
//! (`Standard`, `Medium`, `High`), 5 core tonal palettes (`primary`, `secondary`,
//! `tertiary`, `neutral`, `neutral_variant`, plus `error`), harmonized semantic
//! roles, and ANSI 16 terminal color generation.

use crate::color::contrast::{ensure_accessible_pair, WcagLevel};
use crate::color::{Hct, Srgb};
use crate::glass::compute_glass_uniforms;
use crate::palette::harmonize::{harmonize_toward, ColorHarmony};
use crate::palette::tonal::TonalPalette;
use furryties_ipc::types::ThemeTokens;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Material Design 3 Dynamic Scheme Variant controlling palette hue/chroma derivation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SchemeVariant {
    /// Balanced Material default: calm neutral surfaces with moderate accent chroma.
    #[default]
    TonalSpot,
    /// High-chroma accents with subtle chromatic neutral tinting.
    Vibrant,
    /// Detached playful hue shifts (rotated +120/+240 secondary & tertiary).
    Expressive,
    /// Preserves the exact input seed chroma in primary and harmonized companions.
    Fidelity,
    /// Pure grayscale achromatic obsidian/alabaster aesthetic.
    Monochrome,
    /// Photo-faithful accent extraction keeping source saturation in containers.
    Content,
    /// Saturated primary/secondary/tertiary with achromatic neutral surfaces.
    Rainbow,
}

impl std::fmt::Display for SchemeVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TonalSpot => write!(f, "tonal-spot"),
            Self::Vibrant => write!(f, "vibrant"),
            Self::Expressive => write!(f, "expressive"),
            Self::Fidelity => write!(f, "fidelity"),
            Self::Monochrome => write!(f, "monochrome"),
            Self::Content => write!(f, "content"),
            Self::Rainbow => write!(f, "rainbow"),
        }
    }
}

impl std::str::FromStr for SchemeVariant {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tonal-spot" | "tonal_spot" | "tonalspot" | "default" => Ok(Self::TonalSpot),
            "vibrant" => Ok(Self::Vibrant),
            "expressive" => Ok(Self::Expressive),
            "fidelity" => Ok(Self::Fidelity),
            "monochrome" | "mono" => Ok(Self::Monochrome),
            "content" => Ok(Self::Content),
            "rainbow" => Ok(Self::Rainbow),
            other => Err(format!("unknown scheme variant '{other}'")),
        }
    }
}

/// Accessibility contrast level adjusting tone separation and minimum WCAG guarantees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ContrastLevel {
    /// Standard Material 3 contrast (WCAG AA >= 4.5:1 on body pairs).
    #[default]
    Standard,
    /// Medium enhanced contrast (target >= 5.5:1).
    Medium,
    /// High accessibility contrast (WCAG AAA >= 7.0:1).
    High,
}

impl ContrastLevel {
    pub const fn wcag_level(self) -> WcagLevel {
        match self {
            Self::Standard => WcagLevel::Aa,
            Self::Medium => WcagLevel::Aa,
            Self::High => WcagLevel::Aaa,
        }
    }

    pub const fn numeric(self) -> f64 {
        match self {
            Self::Standard => 0.0,
            Self::Medium => 0.5,
            Self::High => 1.0,
        }
    }
}

/// Configuration for generating a [`ThemeScheme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemeConfig {
    pub dark_mode: bool,
    pub variant: SchemeVariant,
    pub contrast: ContrastLevel,
}

impl Default for SchemeConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            variant: SchemeVariant::TonalSpot,
            contrast: ContrastLevel::Standard,
        }
    }
}

/// Complete set of resolved Material Design 3 + FurrytiesOS semantic color tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticTokens {
    pub primary: Srgb,
    pub on_primary: Srgb,
    pub primary_container: Srgb,
    pub on_primary_container: Srgb,
    pub inverse_primary: Srgb,
    pub secondary: Srgb,
    pub on_secondary: Srgb,
    pub secondary_container: Srgb,
    pub on_secondary_container: Srgb,
    pub tertiary: Srgb,
    pub on_tertiary: Srgb,
    pub tertiary_container: Srgb,
    pub on_tertiary_container: Srgb,
    pub error: Srgb,
    pub on_error: Srgb,
    pub error_container: Srgb,
    pub on_error_container: Srgb,
    pub background: Srgb,
    pub on_background: Srgb,
    pub surface: Srgb,
    pub surface_dim: Srgb,
    pub surface_bright: Srgb,
    pub surface_container_lowest: Srgb,
    pub surface_container_low: Srgb,
    pub surface_container: Srgb,
    pub surface_container_high: Srgb,
    pub surface_container_highest: Srgb,
    pub on_surface: Srgb,
    pub on_surface_variant: Srgb,
    pub inverse_surface: Srgb,
    pub inverse_on_surface: Srgb,
    pub outline: Srgb,
    pub outline_variant: Srgb,
    pub scrim: Srgb,
    pub shadow: Srgb,
    // FurrytiesOS harmonized semantic status colors
    pub success: Srgb,
    pub warning: Srgb,
    pub info: Srgb,
}

/// Full dynamic theme scheme containing source seed, tonal palettes, semantic roles,
/// color harmonies, and terminal ANSI 16 palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeScheme {
    pub seed: Srgb,
    pub seed_hct: Hct,
    pub dark_mode: bool,
    pub variant: SchemeVariant,
    pub contrast: ContrastLevel,
    pub primary: TonalPalette,
    pub secondary: TonalPalette,
    pub tertiary: TonalPalette,
    pub neutral: TonalPalette,
    pub neutral_variant: TonalPalette,
    pub error: TonalPalette,
    pub tokens: SemanticTokens,
    pub harmony: ColorHarmony,
    pub ansi_16: [Srgb; 16],
}

impl ThemeScheme {
    /// Generates a default `TonalSpot` + `Standard` contrast scheme from `seed`.
    pub fn from_seed(seed: Srgb, dark_mode: bool) -> Self {
        Self::from_seed_with_config(
            seed,
            SchemeConfig {
                dark_mode,
                ..SchemeConfig::default()
            },
        )
    }

    /// Generates a full [`ThemeScheme`] using the chosen [`SchemeVariant`] and [`ContrastLevel`].
    pub fn from_seed_with_config(seed: Srgb, cfg: SchemeConfig) -> Self {
        let seed_hct = Hct::from_srgb(seed);
        let h = seed_hct.hue;
        let c = seed_hct.chroma;

        let (primary, secondary, tertiary, neutral, neutral_variant) = match cfg.variant {
            SchemeVariant::TonalSpot => (
                TonalPalette::from_hue_and_chroma(h, c.max(36.0)),
                TonalPalette::from_hue_and_chroma(h, 16.0),
                TonalPalette::from_hue_and_chroma(h + 60.0, 24.0),
                TonalPalette::from_hue_and_chroma(h, 6.0),
                TonalPalette::from_hue_and_chroma(h, 8.0),
            ),
            SchemeVariant::Vibrant => (
                TonalPalette::from_hue_and_chroma(h, 200.0),
                TonalPalette::from_hue_and_chroma(
                    rotate_piecewise(h, &[0.0, 41.0, 61.0, 101.0, 131.0, 181.0, 251.0, 301.0, 360.0], &[18.0, 15.0, 10.0, 12.0, 15.0, 18.0, 15.0, 12.0, 12.0]),
                    24.0,
                ),
                TonalPalette::from_hue_and_chroma(
                    rotate_piecewise(h, &[0.0, 41.0, 61.0, 101.0, 131.0, 181.0, 251.0, 301.0, 360.0], &[35.0, 30.0, 20.0, 25.0, 30.0, 35.0, 30.0, 25.0, 25.0]),
                    32.0,
                ),
                TonalPalette::from_hue_and_chroma(h, 10.0),
                TonalPalette::from_hue_and_chroma(h, 12.0),
            ),
            SchemeVariant::Expressive => (
                TonalPalette::from_hue_and_chroma(h + 240.0, 40.0),
                TonalPalette::from_hue_and_chroma(h + 45.0, 24.0),
                TonalPalette::from_hue_and_chroma(h + 120.0, 32.0),
                TonalPalette::from_hue_and_chroma(h + 15.0, 8.0),
                TonalPalette::from_hue_and_chroma(h + 15.0, 12.0),
            ),
            SchemeVariant::Fidelity => (
                TonalPalette::from_hue_and_chroma(h, c),
                TonalPalette::from_hue_and_chroma(h, (c - 32.0).max(c * 0.5)),
                TonalPalette::from_hue_and_chroma(h + 60.0, (c * 0.75).max(24.0)),
                TonalPalette::from_hue_and_chroma(h, c / 8.0),
                TonalPalette::from_hue_and_chroma(h, (c / 8.0) + 4.0),
            ),
            SchemeVariant::Monochrome => (
                TonalPalette::from_hue_and_chroma(h, 0.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
            ),
            SchemeVariant::Content => (
                TonalPalette::from_hue_and_chroma(h, c.max(24.0)),
                TonalPalette::from_hue_and_chroma(h, (c * 0.35).max(12.0)),
                TonalPalette::from_hue_and_chroma(h + 32.0, (c * 0.55).max(20.0)),
                TonalPalette::from_hue_and_chroma(h, (c / 10.0).min(8.0)),
                TonalPalette::from_hue_and_chroma(h, (c / 6.0).min(12.0)),
            ),
            SchemeVariant::Rainbow => (
                TonalPalette::from_hue_and_chroma(h, 48.0),
                TonalPalette::from_hue_and_chroma(h, 16.0),
                TonalPalette::from_hue_and_chroma(h + 60.0, 24.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
                TonalPalette::from_hue_and_chroma(h, 0.0),
            ),
        };

        let error = TonalPalette::from_hue_and_chroma(25.0, 84.0);
        let harmony = ColorHarmony::from_seed(seed, cfg.dark_mode);
        let tokens = Self::resolve_tokens(
            &primary,
            &secondary,
            &tertiary,
            &neutral,
            &neutral_variant,
            &error,
            &harmony,
            cfg.dark_mode,
            cfg.contrast,
        );
        let ansi_16 = Self::derive_ansi_16(seed, &tokens, cfg.dark_mode);

        Self {
            seed,
            seed_hct,
            dark_mode: cfg.dark_mode,
            variant: cfg.variant,
            contrast: cfg.contrast,
            primary,
            secondary,
            tertiary,
            neutral,
            neutral_variant,
            error,
            tokens,
            harmony,
            ansi_16,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_tokens(
        primary: &TonalPalette,
        secondary: &TonalPalette,
        tertiary: &TonalPalette,
        neutral: &TonalPalette,
        neutral_variant: &TonalPalette,
        error: &TonalPalette,
        harmony: &ColorHarmony,
        dark_mode: bool,
        contrast: ContrastLevel,
    ) -> SemanticTokens {
        let wcag = contrast.wcag_level();

        let (
            p,
            on_p,
            p_cont,
            on_p_cont,
            inv_p,
            s,
            on_s,
            s_cont,
            on_s_cont,
            t,
            on_t,
            t_cont,
            on_t_cont,
            err,
            on_err,
            err_cont,
            on_err_cont,
            bg,
            on_bg,
            surf,
            surf_dim,
            surf_bright,
            sc_lowest,
            sc_low,
            sc,
            sc_high,
            sc_highest,
            on_surf,
            on_surf_var,
            inv_surf,
            inv_on_surf,
            outline,
            outline_var,
        ) = if dark_mode {
            let (p_t, on_p_t, pc_t, on_pc_t, on_s_t, osv_t, out_t) = match contrast {
                ContrastLevel::Standard => (80, 20, 30, 90, 90, 80, 60),
                ContrastLevel::Medium => (87, 12, 30, 95, 95, 87, 70),
                ContrastLevel::High => (95, 0, 25, 100, 100, 95, 80),
            };
            (
                primary.tone(p_t),
                primary.tone(on_p_t),
                primary.tone(pc_t),
                primary.tone(on_pc_t),
                primary.tone(40),
                secondary.tone(p_t),
                secondary.tone(on_p_t),
                secondary.tone(pc_t),
                secondary.tone(on_pc_t),
                tertiary.tone(p_t),
                tertiary.tone(on_p_t),
                tertiary.tone(pc_t),
                tertiary.tone(on_pc_t),
                error.tone(p_t),
                error.tone(on_p_t),
                error.tone(pc_t),
                error.tone(on_pc_t),
                neutral.tone(6),
                neutral.tone(on_s_t),
                neutral.tone(6),
                neutral.tone(6),
                neutral.tone(24),
                neutral.tone(4),
                neutral.tone(10),
                neutral.tone(12),
                neutral.tone(17),
                neutral.tone(22),
                neutral.tone(on_s_t),
                neutral_variant.tone(osv_t),
                neutral.tone(90),
                neutral.tone(20),
                neutral_variant.tone(out_t),
                neutral_variant.tone(30),
            )
        } else {
            let (p_t, on_p_t, pc_t, on_pc_t, on_s_t, osv_t, out_t) = match contrast {
                ContrastLevel::Standard => (40, 100, 90, 10, 10, 30, 50),
                ContrastLevel::Medium => (30, 100, 87, 6, 6, 25, 40),
                ContrastLevel::High => (20, 100, 80, 0, 0, 17, 30),
            };
            (
                primary.tone(p_t),
                primary.tone(on_p_t),
                primary.tone(pc_t),
                primary.tone(on_pc_t),
                primary.tone(80),
                secondary.tone(p_t),
                secondary.tone(on_p_t),
                secondary.tone(pc_t),
                secondary.tone(on_pc_t),
                tertiary.tone(p_t),
                tertiary.tone(on_p_t),
                tertiary.tone(pc_t),
                tertiary.tone(on_pc_t),
                error.tone(p_t),
                error.tone(on_p_t),
                error.tone(pc_t),
                error.tone(on_pc_t),
                neutral.tone(98),
                neutral.tone(on_s_t),
                neutral.tone(98),
                neutral.tone(87),
                neutral.tone(98),
                neutral.tone(100),
                neutral.tone(96),
                neutral.tone(94),
                neutral.tone(92),
                neutral.tone(90),
                neutral.tone(on_s_t),
                neutral_variant.tone(osv_t),
                neutral.tone(20),
                neutral.tone(95),
                neutral_variant.tone(out_t),
                neutral_variant.tone(80),
            )
        };

        // Enforce guaranteed WCAG contrast on every primary foreground/background pair.
        let on_p = ensure_accessible_pair(on_p, p, wcag);
        let on_p_cont = ensure_accessible_pair(on_p_cont, p_cont, wcag);
        let on_s = ensure_accessible_pair(on_s, s, wcag);
        let on_s_cont = ensure_accessible_pair(on_s_cont, s_cont, wcag);
        let on_t = ensure_accessible_pair(on_t, t, wcag);
        let on_t_cont = ensure_accessible_pair(on_t_cont, t_cont, wcag);
        let on_err = ensure_accessible_pair(on_err, err, wcag);
        let on_err_cont = ensure_accessible_pair(on_err_cont, err_cont, wcag);
        let on_surf = ensure_accessible_pair(on_surf, surf, wcag);
        let on_bg = ensure_accessible_pair(on_bg, bg, wcag);
        let on_surf_var = ensure_accessible_pair(on_surf_var, sc, WcagLevel::Aa);

        SemanticTokens {
            primary: p,
            on_primary: on_p,
            primary_container: p_cont,
            on_primary_container: on_p_cont,
            inverse_primary: inv_p,
            secondary: s,
            on_secondary: on_s,
            secondary_container: s_cont,
            on_secondary_container: on_s_cont,
            tertiary: t,
            on_tertiary: on_t,
            tertiary_container: t_cont,
            on_tertiary_container: on_t_cont,
            error: err,
            on_error: on_err,
            error_container: err_cont,
            on_error_container: on_err_cont,
            background: bg,
            on_background: on_bg,
            surface: surf,
            surface_dim: surf_dim,
            surface_bright: surf_bright,
            surface_container_lowest: sc_lowest,
            surface_container_low: sc_low,
            surface_container: sc,
            surface_container_high: sc_high,
            surface_container_highest: sc_highest,
            on_surface: on_surf,
            on_surface_variant: on_surf_var,
            inverse_surface: inv_surf,
            inverse_on_surface: inv_on_surf,
            outline,
            outline_variant: outline_var,
            scrim: Srgb::BLACK,
            shadow: Srgb::BLACK,
            success: ensure_accessible_pair(harmony.semantic_success, surf, WcagLevel::Aa),
            warning: ensure_accessible_pair(harmony.semantic_warning, surf, WcagLevel::Aa),
            info: ensure_accessible_pair(harmony.semantic_info, surf, WcagLevel::Aa),
        }
    }

    /// Generates an ANSI 16-color terminal palette harmonized toward the active seed hue
    /// while guaranteeing legible contrast against the terminal surface background.
    fn derive_ansi_16(seed: Srgb, tokens: &SemanticTokens, dark_mode: bool) -> [Srgb; 16] {
        let base_tone = if dark_mode { 76.0 } else { 42.0 };
        let bright_tone = if dark_mode { 86.0 } else { 32.0 };
        let base_chroma = 54.0;
        let bright_chroma = 64.0;

        let make = |hue: f64, chroma: f64, tone: f64| -> Srgb {
            let raw = Hct::new(hue, chroma, tone).to_srgb();
            let harmonized = harmonize_toward(raw, seed, 12.0);
            ensure_accessible_pair(harmonized, tokens.surface, WcagLevel::AaLarge)
        };

        let black = if dark_mode {
            tokens.surface_container_low
        } else {
            tokens.on_surface
        };
        let white = if dark_mode {
            tokens.on_surface
        } else {
            tokens.surface_container_high
        };
        let bright_black = if dark_mode {
            tokens.outline
        } else {
            tokens.on_surface_variant
        };
        let bright_white = if dark_mode {
            Srgb::WHITE
        } else {
            tokens.surface
        };

        [
            black,                                       // 0 black
            make(24.0, base_chroma, base_tone),          // 1 red
            make(142.0, base_chroma, base_tone),         // 2 green
            make(82.0, base_chroma, base_tone),          // 3 yellow
            make(248.0, base_chroma, base_tone),         // 4 blue
            make(316.0, base_chroma, base_tone),         // 5 magenta
            make(198.0, base_chroma, base_tone),         // 6 cyan
            white,                                       // 7 white
            bright_black,                                // 8 bright black
            make(24.0, bright_chroma, bright_tone),      // 9 bright red
            make(142.0, bright_chroma, bright_tone),     // 10 bright green
            make(82.0, bright_chroma, bright_tone),      // 11 bright yellow
            make(248.0, bright_chroma, bright_tone),     // 12 bright blue
            make(316.0, bright_chroma, bright_tone),     // 13 bright magenta
            make(198.0, bright_chroma, bright_tone),     // 14 bright cyan
            bright_white,                                // 15 bright white
        ]
    }

    /// Converts this scheme into the wire-level [`furryties_ipc::types::ThemeTokens`] payload.
    pub fn to_ipc_tokens(&self, wallpaper: Option<PathBuf>) -> ThemeTokens {
        let mut extra = BTreeMap::new();
        extra.insert("variant".into(), self.variant.to_string());
        extra.insert("background".into(), self.tokens.background.to_hex());
        extra.insert("on_background".into(), self.tokens.on_background.to_hex());
        extra.insert("surface_dim".into(), self.tokens.surface_dim.to_hex());
        extra.insert("surface_bright".into(), self.tokens.surface_bright.to_hex());
        extra.insert(
            "surface_container_lowest".into(),
            self.tokens.surface_container_lowest.to_hex(),
        );
        extra.insert(
            "surface_container_low".into(),
            self.tokens.surface_container_low.to_hex(),
        );
        extra.insert(
            "surface_container_high".into(),
            self.tokens.surface_container_high.to_hex(),
        );
        extra.insert(
            "surface_container_highest".into(),
            self.tokens.surface_container_highest.to_hex(),
        );
        extra.insert(
            "secondary_container".into(),
            self.tokens.secondary_container.to_hex(),
        );
        extra.insert(
            "on_secondary_container".into(),
            self.tokens.on_secondary_container.to_hex(),
        );
        extra.insert("on_tertiary".into(), self.tokens.on_tertiary.to_hex());
        extra.insert(
            "tertiary_container".into(),
            self.tokens.tertiary_container.to_hex(),
        );
        extra.insert(
            "on_tertiary_container".into(),
            self.tokens.on_tertiary_container.to_hex(),
        );
        extra.insert("on_error".into(), self.tokens.on_error.to_hex());
        extra.insert(
            "error_container".into(),
            self.tokens.error_container.to_hex(),
        );
        extra.insert(
            "on_error_container".into(),
            self.tokens.on_error_container.to_hex(),
        );
        extra.insert(
            "inverse_surface".into(),
            self.tokens.inverse_surface.to_hex(),
        );
        extra.insert(
            "inverse_on_surface".into(),
            self.tokens.inverse_on_surface.to_hex(),
        );
        extra.insert(
            "inverse_primary".into(),
            self.tokens.inverse_primary.to_hex(),
        );
        extra.insert(
            "outline_variant".into(),
            self.tokens.outline_variant.to_hex(),
        );
        extra.insert("success".into(), self.tokens.success.to_hex());
        extra.insert("warning".into(), self.tokens.warning.to_hex());
        extra.insert("info".into(), self.tokens.info.to_hex());

        let ansi_16: [String; 16] = std::array::from_fn(|i| self.ansi_16[i].to_hex());

        ThemeTokens {
            seed_hex: self.seed.to_hex(),
            dark_mode: self.dark_mode,
            wallpaper,
            primary: self.tokens.primary.to_hex(),
            on_primary: self.tokens.on_primary.to_hex(),
            primary_container: self.tokens.primary_container.to_hex(),
            on_primary_container: self.tokens.on_primary_container.to_hex(),
            secondary: self.tokens.secondary.to_hex(),
            on_secondary: self.tokens.on_secondary.to_hex(),
            tertiary: self.tokens.tertiary.to_hex(),
            surface: self.tokens.surface.to_hex(),
            surface_container: self.tokens.surface_container.to_hex(),
            on_surface: self.tokens.on_surface.to_hex(),
            on_surface_variant: self.tokens.on_surface_variant.to_hex(),
            outline: self.tokens.outline.to_hex(),
            error: self.tokens.error.to_hex(),
            glass: compute_glass_uniforms(self),
            ansi_16,
            extra,
        }
    }
}

/// Piecewise hue rotation table used by Material `Vibrant` scheme.
fn rotate_piecewise(hue: f64, breakpoints: &[f64], rotations: &[f64]) -> f64 {
    let h = hue.rem_euclid(360.0);
    for i in 0..breakpoints.len().saturating_sub(1) {
        if h >= breakpoints[i] && h < breakpoints[i + 1] {
            return (h + rotations[i]).rem_euclid(360.0);
        }
    }
    h
}
