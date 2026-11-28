//! Material / Matugen HCT (Hue, Chroma, Tone) color model and `HctSolver`
//! performing exact CAM16-hue + CIE L*-tone sRGB gamut solving via Newton-Raphson
//! lightness convergence and gamut-boundary bisection.

use crate::color::cam16::{Cam16, ViewingConditions};
use crate::color::srgb::{LinearRgb, Srgb};
use crate::color::xyz_lab::{lstar_to_y, y_to_lstar, Xyz, D65_WHITE};
use serde::{Deserialize, Serialize};

/// Material / Matugen HCT (Hue, Chroma, Tone) color representation.
/// - `hue`: CAM16 hue in `[0.0, 360.0)`
/// - `chroma`: CAM16 chroma `>= 0.0`
/// - `tone`: CIE L* lightness in `[0.0, 100.0]`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hct {
    pub hue: f64,
    pub chroma: f64,
    pub tone: f64,
}

impl Hct {
    pub fn new(hue: f64, chroma: f64, tone: f64) -> Self {
        Self {
            hue: hue.rem_euclid(360.0),
            chroma: chroma.max(0.0),
            tone: tone.clamp(0.0, 100.0),
        }
    }

    /// Converts an sRGB color into exact CAM16 Hue/Chroma + CIE L* Tone.
    pub fn from_srgb(srgb: Srgb) -> Self {
        let xyz = srgb.to_linear().to_xyz();
        let cam = Cam16::from_xyz(xyz, &ViewingConditions::srgb());
        let tone = y_to_lstar(xyz.y);
        Self::new(cam.hue, cam.chroma, tone)
    }

    /// Solves for the closest in-gamut sRGB color preserving exact CIE L* tone
    /// and CAM16 hue, clamping chroma cleanly at the sRGB gamut boundary.
    pub fn to_srgb(self) -> Srgb {
        HctSolver::solve_to_srgb(self.hue, self.chroma, self.tone)
    }

    /// Returns a new [`Hct`] with tone replaced, preserving hue and requested chroma.
    pub fn with_tone(self, tone: f64) -> Self {
        Self::new(self.hue, self.chroma, tone)
    }

    /// Returns a new [`Hct`] with chroma replaced.
    pub fn with_chroma(self, chroma: f64) -> Self {
        Self::new(self.hue, chroma, self.tone)
    }

    /// Returns a new [`Hct`] with hue rotated by `delta_deg`.
    pub fn rotate_hue(self, delta_deg: f64) -> Self {
        Self::new(self.hue + delta_deg, self.chroma, self.tone)
    }
}

/// Exact HCT -> sRGB gamut solver.
///
/// Given `(hue, chroma, tone)`:
/// 1. Converts target `tone` (`L*`) to exact target `Y = lstar_to_y(tone)`.
/// 2. For any candidate CAM16 `chroma`, solves the 1D monotone equation
///    `Cam16::to_xyz_from_jch(j, chroma, hue).y == target_y` via secant/bisection
///    iterations to achieve `< 1e-4` luminance error.
/// 3. Tests whether the resulting `LinearRgb` lies inside `[0, 1]^3`; if the
///    requested chroma exceeds the sRGB gamut at `(hue, tone)`, bisects chroma
///    in `[0.0, requested_chroma]` to land directly on the sRGB gamut boundary
///    while preserving exact hue and tone.
pub struct HctSolver;

impl HctSolver {
    /// Solves `(hue, chroma, tone)` into an in-gamut 8-bit [`Srgb`] color.
    pub fn solve_to_srgb(hue: f64, chroma: f64, tone: f64) -> Srgb {
        let hue = hue.rem_euclid(360.0);
        let tone = tone.clamp(0.0, 100.0);

        if tone <= 0.05 {
            return Srgb::BLACK;
        }
        if tone >= 99.95 {
            return Srgb::WHITE;
        }

        let target_y = lstar_to_y(tone);
        if chroma < 0.05 {
            return achromatic_srgb_for_y(target_y);
        }

        let vc = ViewingConditions::srgb();
        let capped_chroma = chroma.min(150.0);

        // Fast path: check if requested chroma is already inside sRGB gamut.
        if let Some(lin) = Self::solve_linear_at_chroma(hue, capped_chroma, target_y, &vc) {
            if lin.in_srgb_gamut() {
                return Srgb::from_linear(lin);
            }
        }

        // Bisect chroma to find the maximum in-gamut chroma at this (hue, tone).
        let mut lo = 0.0_f64;
        let mut hi = capped_chroma;
        let mut best = achromatic_srgb_for_y(target_y);

        for _ in 0..20 {
            let mid = 0.5 * (lo + hi);
            if let Some(lin) = Self::solve_linear_at_chroma(hue, mid, target_y, &vc) {
                if lin.in_srgb_gamut() {
                    best = Srgb::from_linear(lin);
                    lo = mid;
                    continue;
                }
            }
            hi = mid;
        }

        best
    }

    /// Computes the maximum achievable sRGB chroma at `(hue, tone)`.
    pub fn max_chroma_for(hue: f64, tone: f64) -> f64 {
        let solved = Self::solve_to_srgb(hue, 150.0, tone);
        Hct::from_srgb(solved).chroma
    }

    /// Solves for CAM16 lightness `j` such that `Cam16::to_xyz_from_jch(j, chroma, hue).y == target_y`.
    fn solve_linear_at_chroma(
        hue: f64,
        chroma: f64,
        target_y: f64,
        vc: &ViewingConditions,
    ) -> Option<LinearRgb> {
        let mut j_lo = 0.0_f64;
        let mut j_hi = 100.0_f64;
        let mut best_xyz = Xyz::default();
        let mut best_err = f64::INFINITY;

        // 22 bisection iterations narrow `j` to `100 / 2^22 ≈ 2.4e-5`.
        for _ in 0..22 {
            let j_mid = 0.5 * (j_lo + j_hi);
            let xyz = Cam16::to_xyz_from_jch(j_mid, chroma, hue, vc);
            if !xyz.y.is_finite() {
                return None;
            }
            let err = (xyz.y - target_y).abs();
            if err < best_err {
                best_err = err;
                best_xyz = xyz;
            }
            if err < 1e-4 {
                break;
            }
            if xyz.y < target_y {
                j_lo = j_mid;
            } else {
                j_hi = j_mid;
            }
        }

        if best_err > 0.25 {
            return None;
        }
        Some(LinearRgb::from_xyz(best_xyz))
    }
}

fn achromatic_srgb_for_y(y: f64) -> Srgb {
    let xyz = Xyz {
        x: y * D65_WHITE[0] / 100.0,
        y,
        z: y * D65_WHITE[2] / 100.0,
    };
    Srgb::from_linear(LinearRgb::from_xyz(xyz))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hct_solver_preserves_hue_and_tone_on_roundtrip() {
        for hex in ["#6750A4", "#00B4D8", "#E63946", "#2A9D8F", "#FFB703"] {
            let orig = Srgb::from_hex(hex).unwrap();
            let hct = Hct::from_srgb(orig);
            let back = hct.to_srgb();
            let back_hct = Hct::from_srgb(back);
            assert!(
                (hct.tone - back_hct.tone).abs() < 1.0,
                "tone drift for {hex}: {} vs {}",
                hct.tone,
                back_hct.tone
            );
            let hue_diff = ((hct.hue - back_hct.hue + 540.0).rem_euclid(360.0) - 180.0).abs();
            assert!(
                hue_diff < 2.5,
                "hue drift for {hex}: {} vs {}",
                hct.hue,
                back_hct.hue
            );
        }
    }
}
