//! WCAG 2.1 contrast ratio solver and W3C APCA (SAPC 0.0.98G-4g) perceptual
//! lightness contrast engine guaranteeing accessible `on_*` foreground tokens.

use crate::color::hct::Hct;
use crate::color::srgb::Srgb;
use crate::color::xyz_lab::{lstar_to_y, y_to_lstar};

/// WCAG 2.1 conformance thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WcagLevel {
    /// Minimum 3.0:1 for large text (>= 18pt / 14pt bold) & UI graphical objects.
    AaLarge,
    /// Minimum 4.5:1 for normal body text.
    Aa,
    /// Enhanced 7.0:1 for high-contrast accessibility mode.
    Aaa,
}

impl WcagLevel {
    pub const fn min_ratio(self) -> f64 {
        match self {
            Self::AaLarge => 3.0,
            Self::Aa => 4.5,
            Self::Aaa => 7.0,
        }
    }
}

/// Computes exact WCAG 2.1 contrast ratio between two sRGB colors (`1.0..=21.0`).
pub fn contrast_ratio(fg: Srgb, bg: Srgb) -> f64 {
    let l1 = fg.relative_luminance();
    let l2 = bg.relative_luminance();
    let lighter = l1.max(l2);
    let darker = l1.min(l2);
    (lighter + 0.05) / (darker + 0.05)
}

/// Computes WCAG 2.1 contrast ratio directly from two CIE L* tones (`0.0..=100.0`).
pub fn contrast_ratio_of_tones(t1: f64, t2: f64) -> f64 {
    let y1 = lstar_to_y(t1.clamp(0.0, 100.0)) / 100.0;
    let y2 = lstar_to_y(t2.clamp(0.0, 100.0)) / 100.0;
    let lighter = y1.max(y2);
    let darker = y1.min(y2);
    (lighter + 0.05) / (darker + 0.05)
}

/// Computes the lightest tone >= `tone` achieving at least `ratio` contrast, or `None` if unreachable.
pub fn lighter_tone(tone: f64, ratio: f64) -> Option<f64> {
    if !(0.0..=100.0).contains(&tone) || ratio < 1.0 {
        return None;
    }
    let dark_y = lstar_to_y(tone);
    let light_y = ratio * (dark_y + 5.0) - 5.0;
    if !(0.0..=100.0).contains(&light_y) {
        return None;
    }
    let candidate = y_to_lstar(light_y);
    if contrast_ratio_of_tones(candidate, tone) + 1e-3 >= ratio {
        Some(candidate.clamp(0.0, 100.0))
    } else {
        None
    }
}

/// Computes the darkest tone <= `tone` achieving at least `ratio` contrast, or `None` if unreachable.
pub fn darker_tone(tone: f64, ratio: f64) -> Option<f64> {
    if !(0.0..=100.0).contains(&tone) || ratio < 1.0 {
        return None;
    }
    let light_y = lstar_to_y(tone);
    let dark_y = ((light_y + 5.0) / ratio) - 5.0;
    if !(0.0..=100.0).contains(&dark_y) {
        return None;
    }
    let candidate = y_to_lstar(dark_y);
    if contrast_ratio_of_tones(tone, candidate) + 1e-3 >= ratio {
        Some(candidate.clamp(0.0, 100.0))
    } else {
        None
    }
}

/// Solves for an accessible foreground tone on `bg_tone` meeting `min_ratio`,
/// preferring `prefer_light` when both directions satisfy the contrast budget.
pub fn solve_accessible_tone(bg_tone: f64, min_ratio: f64, prefer_light: bool) -> f64 {
    let light = lighter_tone(bg_tone, min_ratio);
    let dark = darker_tone(bg_tone, min_ratio);
    match (prefer_light, light, dark) {
        (true, Some(t), _) => t,
        (true, None, Some(t)) => t,
        (false, _, Some(t)) => t,
        (false, Some(t), None) => t,
        _ => {
            if contrast_ratio_of_tones(100.0, bg_tone) >= contrast_ratio_of_tones(0.0, bg_tone) {
                100.0
            } else {
                0.0
            }
        }
    }
}

/// Adjusts an existing foreground color's HCT tone so it meets `level` contrast
/// against `background` while preserving its perceptual hue and chroma.
pub fn ensure_accessible_pair(fg: Srgb, bg: Srgb, level: WcagLevel) -> Srgb {
    let min_ratio = level.min_ratio();
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    let fg_hct = Hct::from_srgb(fg);
    let bg_hct = Hct::from_srgb(bg);
    let prefer_light = bg_hct.tone < 50.0;
    let target_tone = solve_accessible_tone(bg_hct.tone, min_ratio + 0.15, prefer_light);
    let candidate = Hct::new(fg_hct.hue, fg_hct.chroma, target_tone).to_srgb();
    if contrast_ratio(candidate, bg) >= min_ratio {
        candidate
    } else if contrast_ratio(Srgb::WHITE, bg) >= contrast_ratio(Srgb::BLACK, bg) {
        Srgb::WHITE
    } else {
        Srgb::BLACK
    }
}

/// W3C APCA (SAPC 0.0.98G-4g) perceptual lightness contrast (`Lc` in `-108..=+106`).
///
/// Positive values indicate dark text on a light background; negative values
/// indicate light text on a dark background. `|Lc| >= 60` is recommended for
/// standard body copy and `|Lc| >= 75` for fluent small text.
pub fn apca_contrast(text: Srgb, background: Srgb) -> f64 {
    const MAIN_TRC: f64 = 2.4;
    const S_RCO: f64 = 0.2126729;
    const S_GCO: f64 = 0.7151522;
    const S_BCO: f64 = 0.0721750;
    const NORM_BG: f64 = 0.56;
    const NORM_TXT: f64 = 0.57;
    const REV_TXT: f64 = 0.62;
    const REV_BG: f64 = 0.65;
    const BLK_THRS: f64 = 0.022;
    const BLK_CLMP: f64 = 1.414;
    const SCALE_BOW: f64 = 1.14;
    const SCALE_WOB: f64 = 1.14;
    const LO_BOW_OFFSET: f64 = 0.027;
    const LO_WOB_OFFSET: f64 = 0.027;
    const LO_CLIP: f64 = 0.1;
    const DELTA_Y_MIN: f64 = 0.0005;

    let y_srgb = |c: Srgb| -> f64 {
        let r = (c.r as f64 / 255.0).powf(MAIN_TRC);
        let g = (c.g as f64 / 255.0).powf(MAIN_TRC);
        let b = (c.b as f64 / 255.0).powf(MAIN_TRC);
        let y = S_RCO * r + S_GCO * g + S_BCO * b;
        if y < BLK_THRS {
            y + (BLK_THRS - y).powf(BLK_CLMP)
        } else {
            y
        }
    };

    let y_txt = y_srgb(text);
    let y_bg = y_srgb(background);
    if (y_bg - y_txt).abs() < DELTA_Y_MIN {
        return 0.0;
    }

    let output = if y_bg > y_txt {
        let sapc = (y_bg.powf(NORM_BG) - y_txt.powf(NORM_TXT)) * SCALE_BOW;
        if sapc < LO_CLIP {
            0.0
        } else {
            sapc - LO_BOW_OFFSET
        }
    } else {
        let sapc = (y_bg.powf(REV_BG) - y_txt.powf(REV_TXT)) * SCALE_WOB;
        if sapc > -LO_CLIP {
            0.0
        } else {
            sapc + LO_WOB_OFFSET
        }
    };

    output * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_and_apca_extremes() {
        assert!((contrast_ratio(Srgb::WHITE, Srgb::BLACK) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(Srgb::WHITE, Srgb::WHITE) - 1.0).abs() < 0.001);

        let lc_dark_on_light = apca_contrast(Srgb::BLACK, Srgb::WHITE);
        let lc_light_on_dark = apca_contrast(Srgb::WHITE, Srgb::BLACK);
        assert!(lc_dark_on_light > 100.0);
        assert!(lc_light_on_dark < -100.0);
    }

    #[test]
    fn ensure_accessible_pair_guarantees_aa() {
        let bg = Srgb::from_hex("#222430").unwrap();
        let low_contrast_fg = Srgb::from_hex("#3A3E52").unwrap();
        let fixed = ensure_accessible_pair(low_contrast_fg, bg, WcagLevel::Aa);
        assert!(contrast_ratio(fixed, bg) >= 4.5);
    }
}
