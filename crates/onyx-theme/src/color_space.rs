//! Exact color space conversions:
//! sRGB <-> Linear RGB <-> CIE XYZ (D65) <-> CIE L*a*b* <-> CAM16 / HCT.

use crate::{Result, ThemeError};
use serde::{Deserialize, Serialize};

/// Standard D65 white point in CIE XYZ (Y = 100.0).
pub const D65_WHITE: [f64; 3] = [95.047, 100.0, 108.883];

/// 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Srgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Srgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB` or `RRGGBB`.
    pub fn from_hex(hex: &str) -> Result<Self> {
        let s = hex.trim().trim_start_matches('#');
        if s.len() != 6 {
            return Err(ThemeError::InvalidHex(hex.to_string()));
        }
        let r = u8::from_str_radix(&s[0..2], 16)
            .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
        let g = u8::from_str_radix(&s[2..4], 16)
            .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
        let b = u8::from_str_radix(&s[4..6], 16)
            .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
        Ok(Self { r, g, b })
    }

    /// Formats as `#RRGGBB` uppercase.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Returns normalized floating-point RGBA `[r, g, b, alpha]`.
    pub fn to_rgba_f32(self, alpha: f32) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            alpha.clamp(0.0, 1.0),
        ]
    }

    pub fn to_linear(self) -> LinearRgb {
        LinearRgb {
            r: srgb_channel_to_linear(self.r as f64 / 255.0),
            g: srgb_channel_to_linear(self.g as f64 / 255.0),
            b: srgb_channel_to_linear(self.b as f64 / 255.0),
        }
    }

    pub fn from_linear(lin: LinearRgb) -> Self {
        Self {
            r: (linear_channel_to_srgb(lin.r).clamp(0.0, 1.0) * 255.0).round() as u8,
            g: (linear_channel_to_srgb(lin.g).clamp(0.0, 1.0) * 255.0).round() as u8,
            b: (linear_channel_to_srgb(lin.b).clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }
}

/// Linearized RGB in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearRgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl LinearRgb {
    pub fn to_xyz(self) -> Xyz {
        // IEC 61966-2-1 sRGB -> XYZ D65 (scaled to Y=100)
        let x = (0.41233895 * self.r + 0.35762064 * self.g + 0.18051042 * self.b) * 100.0;
        let y = (0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b) * 100.0;
        let z = (0.01932141 * self.r + 0.11916382 * self.g + 0.95034478 * self.b) * 100.0;
        Xyz { x, y, z }
    }

    pub fn from_xyz(xyz: Xyz) -> Self {
        let x = xyz.x / 100.0;
        let y = xyz.y / 100.0;
        let z = xyz.z / 100.0;
        Self {
            r: 3.2413774792388685 * x - 1.5376652402851851 * y - 0.49885366846268053 * z,
            g: -0.9691452513005321 * x + 1.8758853451067872 * y + 0.04156585616912061 * z,
            b: 0.05562093689691305 * x - 0.20395524564742123 * y + 1.0571799111220335 * z,
        }
    }
}

/// CIE 1931 XYZ tristimulus values (D65, Y in `0..100`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xyz {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Xyz {
    pub fn to_lab(self) -> Lab {
        let fx = lab_f(self.x / D65_WHITE[0]);
        let fy = lab_f(self.y / D65_WHITE[1]);
        let fz = lab_f(self.z / D65_WHITE[2]);
        Lab {
            l: 116.0 * fy - 16.0,
            a: 500.0 * (fx - fy),
            b: 200.0 * (fy - fz),
        }
    }

    pub fn from_lab(lab: Lab) -> Self {
        let fy = (lab.l + 16.0) / 116.0;
        let fx = lab.a / 500.0 + fy;
        let fz = fy - lab.b / 200.0;
        Self {
            x: lab_f_inv(fx) * D65_WHITE[0],
            y: lab_f_inv(fy) * D65_WHITE[1],
            z: lab_f_inv(fz) * D65_WHITE[2],
        }
    }
}

/// CIE L*a*b* perceptual color space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// Material / Matugen HCT (Hue, Chroma, Tone) color representation.
/// - `hue`: degrees in `[0.0, 360.0)`
/// - `chroma`: perceptual colorfulness `>= 0.0` (typically `0..120`)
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

    /// Converts an sRGB color to HCT using CAM16-inspired cone adaptation + CIE L* tone.
    pub fn from_srgb(srgb: Srgb) -> Self {
        let xyz = srgb.to_linear().to_xyz();
        let lab = xyz.to_lab();
        let (hue, chroma) = cam16_hue_chroma(xyz);
        Self::new(hue, chroma, lab.l)
    }

    /// Converts HCT back into the closest in-gamut sRGB color using binary search on chroma.
    pub fn to_srgb(self) -> Srgb {
        if self.tone <= 0.05 {
            return Srgb::new(0, 0, 0);
        }
        if self.tone >= 99.95 {
            return Srgb::new(255, 255, 255);
        }
        if self.chroma < 0.01 {
            let y = lstar_to_y(self.tone);
            let xyz = Xyz {
                x: y * D65_WHITE[0] / 100.0,
                y,
                z: y * D65_WHITE[2] / 100.0,
            };
            return Srgb::from_linear(LinearRgb::from_xyz(xyz));
        }

        let hue_rad = self.hue.to_radians();
        let mut lo = 0.0_f64;
        let mut hi = self.chroma.min(130.0);
        let mut best = Srgb::new(128, 128, 128);

        for _ in 0..18 {
            let mid = 0.5 * (lo + hi);
            let lab = Lab {
                l: self.tone,
                a: mid * hue_rad.cos(),
                b: mid * hue_rad.sin(),
            };
            let lin = LinearRgb::from_xyz(Xyz::from_lab(lab));
            if in_srgb_gamut(lin) {
                best = Srgb::from_linear(lin);
                lo = mid;
            } else {
                hi = mid;
            }
        }
        best
    }
}

fn in_srgb_gamut(lin: LinearRgb) -> bool {
    const EPS: f64 = 1e-4;
    lin.r >= -EPS
        && lin.r <= 1.0 + EPS
        && lin.g >= -EPS
        && lin.g <= 1.0 + EPS
        && lin.b >= -EPS
        && lin.b <= 1.0 + EPS
}

fn srgb_channel_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_channel_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn lab_f(t: f64) -> f64 {
    const E: f64 = 216.0 / 24389.0;
    const K: f64 = 24389.0 / 27.0;
    if t > E {
        t.cbrt()
    } else {
        (K * t + 16.0) / 116.0
    }
}

fn lab_f_inv(ft: f64) -> f64 {
    const E: f64 = 216.0 / 24389.0;
    const K: f64 = 24389.0 / 27.0;
    let ft3 = ft * ft * ft;
    if ft3 > E {
        ft3
    } else {
        (116.0 * ft - 16.0) / K
    }
}

fn lstar_to_y(lstar: f64) -> f64 {
    lab_f_inv((lstar + 16.0) / 116.0) * 100.0
}

/// Computes CAM16 CAT16 cone-adapted hue (degrees) and chroma from CIE XYZ.
fn cam16_hue_chroma(xyz: Xyz) -> (f64, f64) {
    // CAT16 matrix
    let r = 0.401288 * xyz.x + 0.650173 * xyz.y - 0.051461 * xyz.z;
    let g = -0.250268 * xyz.x + 1.204414 * xyz.y + 0.045854 * xyz.z;
    let b = -0.002079 * xyz.x + 0.048952 * xyz.y + 0.953127 * xyz.z;

    let fl = 0.3884814537800353; // standard sRGB viewing conditions (L_A = 64/pi/5)
    let compress = |v: f64| -> f64 {
        let sign = v.signum();
        let x = (fl * v.abs() / 100.0).powf(0.42);
        sign * (400.0 * x) / (x + 27.13)
    };

    let ra = compress(r);
    let ga = compress(g);
    let ba = compress(b);

    let a = ra - (12.0 * ga) / 11.0 + ba / 11.0;
    let b_opp = (ra + ga - 2.0 * ba) / 9.0;
    let hue = b_opp.atan2(a).to_degrees().rem_euclid(360.0);
    let chroma = (a * a + b_opp * b_opp).sqrt() * 2.2;
    (hue, chroma)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = Srgb::from_hex("#6750A4").unwrap();
        assert_eq!(c, Srgb::new(0x67, 0x50, 0xA4));
        assert_eq!(c.to_hex(), "#6750A4");
    }

    #[test]
    fn srgb_xyz_lab_roundtrip() {
        let orig = Srgb::new(103, 80, 164);
        let lab = orig.to_linear().to_xyz().to_lab();
        let back = Srgb::from_linear(LinearRgb::from_xyz(Xyz::from_lab(lab)));
        assert!((orig.r as i16 - back.r as i16).abs() <= 1);
        assert!((orig.g as i16 - back.g as i16).abs() <= 1);
        assert!((orig.b as i16 - back.b as i16).abs() <= 1);
    }

    #[test]
    fn hct_extremes() {
        assert_eq!(Hct::new(200.0, 40.0, 0.0).to_srgb(), Srgb::new(0, 0, 0));
        assert_eq!(
            Hct::new(200.0, 40.0, 100.0).to_srgb(),
            Srgb::new(255, 255, 255)
        );
    }
}
