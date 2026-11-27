//! 13-tone Material/Matugen tonal palette generation (`0..100`) for
//! `primary`, `secondary`, `tertiary`, `neutral`, `neutral_variant`, and `error`
//! in both Dark and Light modes.

use crate::color_space::{Hct, Srgb};
use crate::export::generate_ansi_16;
use crate::glass_uniforms::compute_glass_uniforms;
use onyx_ipc::types::ThemeTokens;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Standard 13 Material Design 3 / Matugen tone stops.
pub const TONE_STOPS: [u8; 13] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 99, 100];

/// A single hue/chroma tonal ramp with precomputed 13 tone stops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonalPalette {
    pub hue: f64,
    pub chroma: f64,
    pub tones: BTreeMap<u8, Srgb>,
}

impl TonalPalette {
    pub fn new(hue: f64, chroma: f64) -> Self {
        let mut tones = BTreeMap::new();
        for &t in &TONE_STOPS {
            tones.insert(t, Hct::new(hue, chroma, t as f64).to_srgb());
        }
        Self {
            hue: hue.rem_euclid(360.0),
            chroma: chroma.max(0.0),
            tones,
        }
    }

    /// Returns the color at tone `t` (0..=100), computing on demand if not in `TONE_STOPS`.
    pub fn tone(&self, t: u8) -> Srgb {
        if let Some(&c) = self.tones.get(&t) {
            c
        } else {
            Hct::new(self.hue, self.chroma, t as f64).to_srgb()
        }
    }
}

/// Complete 6-palette Matugen scheme derived from a single seed color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeScheme {
    pub seed: Srgb,
    pub dark_mode: bool,
    pub primary: TonalPalette,
    pub secondary: TonalPalette,
    pub tertiary: TonalPalette,
    pub neutral: TonalPalette,
    pub neutral_variant: TonalPalette,
    pub error: TonalPalette,
}

impl ThemeScheme {
    /// Derives all 6 tonal palettes from `seed` using HCT hue/chroma relationships.
    pub fn from_seed(seed: Srgb, dark_mode: bool) -> Self {
        let hct = Hct::from_srgb(seed);
        let hue = hct.hue;
        let primary_chroma = hct.chroma.max(36.0);

        Self {
            seed,
            dark_mode,
            primary: TonalPalette::new(hue, primary_chroma),
            secondary: TonalPalette::new(hue, 16.0),
            tertiary: TonalPalette::new((hue + 60.0).rem_euclid(360.0), 24.0),
            neutral: TonalPalette::new(hue, 4.0),
            neutral_variant: TonalPalette::new(hue, 8.0),
            error: TonalPalette::new(25.0, 84.0),
        }
    }

    pub fn primary_color(&self) -> Srgb {
        if self.dark_mode {
            self.primary.tone(80)
        } else {
            self.primary.tone(40)
        }
    }

    pub fn on_primary_color(&self) -> Srgb {
        if self.dark_mode {
            self.primary.tone(20)
        } else {
            self.primary.tone(100)
        }
    }

    pub fn primary_container_color(&self) -> Srgb {
        if self.dark_mode {
            self.primary.tone(30)
        } else {
            self.primary.tone(90)
        }
    }

    pub fn on_primary_container_color(&self) -> Srgb {
        if self.dark_mode {
            self.primary.tone(90)
        } else {
            self.primary.tone(10)
        }
    }

    pub fn secondary_color(&self) -> Srgb {
        if self.dark_mode {
            self.secondary.tone(80)
        } else {
            self.secondary.tone(40)
        }
    }

    pub fn on_secondary_color(&self) -> Srgb {
        if self.dark_mode {
            self.secondary.tone(20)
        } else {
            self.secondary.tone(100)
        }
    }

    pub fn tertiary_color(&self) -> Srgb {
        if self.dark_mode {
            self.tertiary.tone(80)
        } else {
            self.tertiary.tone(40)
        }
    }

    pub fn surface_color(&self) -> Srgb {
        if self.dark_mode {
            self.neutral.tone(6)
        } else {
            self.neutral.tone(98)
        }
    }

    pub fn surface_container_color(&self) -> Srgb {
        if self.dark_mode {
            self.neutral.tone(12)
        } else {
            self.neutral.tone(94)
        }
    }

    pub fn on_surface_color(&self) -> Srgb {
        if self.dark_mode {
            self.neutral.tone(90)
        } else {
            self.neutral.tone(10)
        }
    }

    pub fn on_surface_variant_color(&self) -> Srgb {
        if self.dark_mode {
            self.neutral_variant.tone(80)
        } else {
            self.neutral_variant.tone(30)
        }
    }

    pub fn outline_color(&self) -> Srgb {
        if self.dark_mode {
            self.neutral_variant.tone(60)
        } else {
            self.neutral_variant.tone(50)
        }
    }

    pub fn error_color(&self) -> Srgb {
        if self.dark_mode {
            self.error.tone(80)
        } else {
            self.error.tone(40)
        }
    }

    /// Converts this scheme into the IPC [`ThemeTokens`] payload.
    pub fn to_ipc_tokens(&self, wallpaper: Option<PathBuf>) -> ThemeTokens {
        let glass = compute_glass_uniforms(self);
        let ansi_16 = generate_ansi_16(self);
        ThemeTokens {
            seed_hex: self.seed.to_hex(),
            dark_mode: self.dark_mode,
            wallpaper,
            primary: self.primary_color().to_hex(),
            on_primary: self.on_primary_color().to_hex(),
            primary_container: self.primary_container_color().to_hex(),
            on_primary_container: self.on_primary_container_color().to_hex(),
            secondary: self.secondary_color().to_hex(),
            on_secondary: self.on_secondary_color().to_hex(),
            tertiary: self.tertiary_color().to_hex(),
            surface: self.surface_color().to_hex(),
            surface_container: self.surface_container_color().to_hex(),
            on_surface: self.on_surface_color().to_hex(),
            on_surface_variant: self.on_surface_variant_color().to_hex(),
            outline: self.outline_color().to_hex(),
            error: self.error_color().to_hex(),
            glass,
            ansi_16,
            extra: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_13_tones_dark_and_light() {
        let seed = Srgb::from_hex("#3A86FF").unwrap();
        let dark = ThemeScheme::from_seed(seed, true);
        let light = ThemeScheme::from_seed(seed, false);

        assert_eq!(dark.primary.tones.len(), 13);
        assert_eq!(light.neutral.tones.len(), 13);
        assert_ne!(dark.surface_color(), light.surface_color());
    }
}
