//! Material / Matugen HCT Tonal Palette generation.
//!
//! Provides both the classic 13-stop scale (`TONE_STOPS`) and the full 24-stop
//! Material 3 surface/elevation scale (`EXTENDED_TONE_STOPS`: 0, 4, 6, 10, 12,
//! 17, 20, 22, 24, 25, 30, 35, 40, 50, 60, 70, 80, 87, 90, 92, 94, 95, 96, 98, 99, 100),
//! with O(1) cached tone lookups and key-color peak chroma solving.

use crate::color::{Hct, Srgb};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Classic 13 Material tonal stops.
pub const TONE_STOPS: [u8; 13] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 99, 100];

/// Extended 26 Material Design 3 + Furryties Liquid Glass surface/container tonal stops.
pub const EXTENDED_TONE_STOPS: [u8; 26] = [
    0, 4, 6, 10, 12, 17, 20, 22, 24, 25, 30, 35, 40, 50, 60, 70, 80, 87, 90, 92, 94, 95, 96, 98,
    99, 100,
];

/// A single hue-and-chroma HCT tonal ramp cached across discrete tone stops `0..=100`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonalPalette {
    pub hue: f64,
    pub chroma: f64,
    /// Representative peak-chroma color along this hue/chroma curve.
    pub key_color: Srgb,
    /// Precomputed tone stop table (`0..=100` -> `Srgb`).
    pub tones: BTreeMap<u8, Srgb>,
}

impl TonalPalette {
    /// Builds a tonal palette from an HCT hue (`0..360`) and target chroma (`>= 0`).
    pub fn from_hue_and_chroma(hue: f64, chroma: f64) -> Self {
        let norm_hue = hue.rem_euclid(360.0);
        let norm_chroma = chroma.max(0.0);
        let mut tones = BTreeMap::new();
        for &stop in &EXTENDED_TONE_STOPS {
            let srgb = Hct::new(norm_hue, norm_chroma, stop as f64).to_srgb();
            tones.insert(stop, srgb);
        }
        let key_color = Self::solve_key_color(norm_hue, norm_chroma);
        Self {
            hue: norm_hue,
            chroma: norm_chroma,
            key_color,
            tones,
        }
    }

    /// Builds a tonal palette directly from an [`Hct`] value, preserving its hue and chroma.
    pub fn from_hct(hct: Hct) -> Self {
        Self::from_hue_and_chroma(hct.hue, hct.chroma)
    }

    /// Builds a tonal palette from an sRGB color.
    pub fn from_srgb(color: Srgb) -> Self {
        Self::from_hct(Hct::from_srgb(color))
    }

    /// Returns the sRGB color at exact integer tone `0..=100`.
    /// Uses the precomputed table for standard/extended stops and solves on demand otherwise.
    pub fn tone(&self, tone: u8) -> Srgb {
        let clamped = tone.min(100);
        if let Some(&cached) = self.tones.get(&clamped) {
            cached
        } else {
            Hct::new(self.hue, self.chroma, clamped as f64).to_srgb()
        }
    }

    /// Returns the [`Hct`] color at exact floating-point tone `0.0..=100.0`.
    pub fn hct_at(&self, tone: f64) -> Hct {
        let srgb = Hct::new(self.hue, self.chroma, tone.clamp(0.0, 100.0)).to_srgb();
        Hct::from_srgb(srgb)
    }

    /// Returns the classic 13-stop `(tone, Srgb)` table.
    pub fn classic_stops(&self) -> Vec<(u8, Srgb)> {
        TONE_STOPS.iter().map(|&t| (t, self.tone(t))).collect()
    }

    /// Returns the full extended 26-stop `(tone, Srgb)` table.
    pub fn extended_stops(&self) -> Vec<(u8, Srgb)> {
        EXTENDED_TONE_STOPS
            .iter()
            .map(|&t| (t, self.tone(t)))
            .collect()
    }

    /// Finds the tone in `0..=100` where `(hue, chroma)` achieves maximum actual
    /// in-gamut chroma (or exact requested chroma closest to tone 50), matching
    /// Material Color Utilities' `KeyColor` solver.
    fn solve_key_color(hue: f64, requested_chroma: f64) -> Srgb {
        if requested_chroma <= 0.5 {
            return Hct::new(hue, 0.0, 50.0).to_srgb();
        }
        let mut best_tone = 50.0_f64;
        let mut best_chroma = -1.0_f64;

        // Coarse scan every 5 tones to bracket the sRGB gamut ridge.
        for step in 1..20 {
            let t = (step * 5) as f64;
            let actual = Hct::from_srgb(Hct::new(hue, requested_chroma, t).to_srgb());
            if actual.chroma > best_chroma {
                best_chroma = actual.chroma;
                best_tone = t;
            }
        }

        // Golden-section local refinement around the coarse peak.
        let mut lo = (best_tone - 6.0).max(1.0);
        let mut hi = (best_tone + 6.0).min(99.0);
        for _ in 0..8 {
            let m1 = lo + (hi - lo) * 0.382;
            let m2 = lo + (hi - lo) * 0.618;
            let c1 = Hct::from_srgb(Hct::new(hue, requested_chroma, m1).to_srgb()).chroma;
            let c2 = Hct::from_srgb(Hct::new(hue, requested_chroma, m2).to_srgb()).chroma;
            if c1 < c2 {
                lo = m1;
            } else {
                hi = m2;
            }
        }

        let peak_tone = 0.5 * (lo + hi);
        Hct::new(hue, requested_chroma, peak_tone).to_srgb()
    }
}
