//! Perceptual color harmonization, CAM16-UCS blending, color wheel harmonies,
//! and Oklab perceptually uniform gradient synthesis.

use crate::color::{Cam16, Hct, Oklab, Srgb, ViewingConditions};
use serde::{Deserialize, Serialize};

/// Material Design 3 hue harmonization: shifts `design_color`'s CAM16 hue up to
/// `max_rotation_deg` (Material default = `15.0°`) toward `source_color`'s hue
/// while preserving `design_color`'s original chroma and CIE L* tone.
pub fn harmonize_toward(design_color: Srgb, source_color: Srgb, max_rotation_deg: f64) -> Srgb {
    let from = Hct::from_srgb(design_color);
    let to = Hct::from_srgb(source_color);
    let diff = shortest_signed_hue_diff(from.hue, to.hue);
    let cap = max_rotation_deg.abs().min(180.0);
    let shift = (diff * 0.5).clamp(-cap, cap);
    Hct::new(from.hue + shift, from.chroma, from.tone).to_srgb()
}

/// Blends `from` toward `to` by `amount` (`0.0..=1.0`) in CAM16-UCS perceptual space.
pub fn blend_cam16_ucs(from: Srgb, to: Srgb, amount: f64) -> Srgb {
    let t = amount.clamp(0.0, 1.0);
    if t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    let vc = ViewingConditions::srgb();
    let c1 = Cam16::from_srgb(from);
    let c2 = Cam16::from_srgb(to);

    let jstar = c1.jstar + (c2.jstar - c1.jstar) * t;
    let astar = c1.astar + (c2.astar - c1.astar) * t;
    let bstar = c1.bstar + (c2.bstar - c1.bstar) * t;

    let blended_cam = Cam16::from_ucs(jstar, astar, bstar, &vc);
    let tone = Hct::from_srgb(from).tone + (Hct::from_srgb(to).tone - Hct::from_srgb(from).tone) * t;
    Hct::new(blended_cam.hue, blended_cam.chroma, tone).to_srgb()
}

/// Generates an N-stop perceptually uniform gradient between `start` and `end` in Oklab space.
pub fn oklab_gradient(start: Srgb, end: Srgb, steps: usize) -> Vec<Srgb> {
    if steps == 0 {
        return Vec::new();
    }
    if steps == 1 {
        return vec![start];
    }
    let a = Oklab::from_srgb(start);
    let b = Oklab::from_srgb(end);
    (0..steps)
        .map(|i| {
            let t = i as f64 / (steps - 1) as f64;
            Oklab {
                l: a.l + (b.l - a.l) * t,
                a: a.a + (b.a - a.a) * t,
                b: a.b + (b.b - a.b) * t,
            }
            .to_srgb()
        })
        .collect()
}

/// Signed shortest angular difference `to - from` in `[-180.0, 180.0]`.
#[inline]
pub fn shortest_signed_hue_diff(from: f64, to: f64) -> f64 {
    let d = (to - from).rem_euclid(360.0);
    if d > 180.0 {
        d - 360.0
    } else {
        d
    }
}

/// Complementary hue (`+180°`).
#[inline]
pub fn complementary_hue(hue: f64) -> f64 {
    (hue + 180.0).rem_euclid(360.0)
}

/// Analogous hues (`-30°`, `+30°`).
#[inline]
pub fn analogous_hues(hue: f64) -> (f64, f64) {
    ((hue - 30.0).rem_euclid(360.0), (hue + 30.0).rem_euclid(360.0))
}

/// Split-complementary hues (`+150°`, `+210°`).
#[inline]
pub fn split_complementary_hues(hue: f64) -> (f64, f64) {
    ((hue + 150.0).rem_euclid(360.0), (hue + 210.0).rem_euclid(360.0))
}

/// Triadic hues (`+120°`, `+240°`).
#[inline]
pub fn triadic_hues(hue: f64) -> (f64, f64) {
    ((hue + 120.0).rem_euclid(360.0), (hue + 240.0).rem_euclid(360.0))
}

/// Complete perceptual color harmony bundle computed from a seed color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorHarmony {
    pub seed: Srgb,
    pub complement: Srgb,
    pub analogous: [Srgb; 2],
    pub split_complementary: [Srgb; 2],
    pub triadic: [Srgb; 2],
    /// Harmonized semantic accents (success green, warning amber, info cyan, danger red).
    pub semantic_success: Srgb,
    pub semantic_warning: Srgb,
    pub semantic_info: Srgb,
    pub semantic_danger: Srgb,
}

impl ColorHarmony {
    /// Computes harmonic companion accents and harmonized status colors for `seed`.
    pub fn from_seed(seed: Srgb, dark_mode: bool) -> Self {
        let hct = Hct::from_srgb(seed);
        let target_tone = if dark_mode { 78.0 } else { 42.0 };
        let chroma = hct.chroma.clamp(32.0, 68.0);

        let comp = Hct::new(complementary_hue(hct.hue), chroma, target_tone).to_srgb();
        let (a1, a2) = analogous_hues(hct.hue);
        let (sc1, sc2) = split_complementary_hues(hct.hue);
        let (t1, t2) = triadic_hues(hct.hue);

        let base_success = Hct::new(142.0, 52.0, target_tone).to_srgb();
        let base_warning = Hct::new(72.0, 62.0, target_tone).to_srgb();
        let base_info = Hct::new(228.0, 54.0, target_tone).to_srgb();
        let base_danger = Hct::new(24.0, 66.0, target_tone).to_srgb();

        Self {
            seed,
            complement: comp,
            analogous: [
                Hct::new(a1, chroma, target_tone).to_srgb(),
                Hct::new(a2, chroma, target_tone).to_srgb(),
            ],
            split_complementary: [
                Hct::new(sc1, chroma, target_tone).to_srgb(),
                Hct::new(sc2, chroma, target_tone).to_srgb(),
            ],
            triadic: [
                Hct::new(t1, chroma, target_tone).to_srgb(),
                Hct::new(t2, chroma, target_tone).to_srgb(),
            ],
            semantic_success: harmonize_toward(base_success, seed, 14.0),
            semantic_warning: harmonize_toward(base_warning, seed, 12.0),
            semantic_info: harmonize_toward(base_info, seed, 15.0),
            semantic_danger: harmonize_toward(base_danger, seed, 10.0),
        }
    }
}
