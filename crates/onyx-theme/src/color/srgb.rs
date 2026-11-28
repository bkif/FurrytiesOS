//! sRGB and Linear RGB representations, IEC 61966-2-1 transfer functions,
//! hex parsing/formatting, ARGB packing, and relative luminance.

use crate::{Result, ThemeError};
use serde::{Deserialize, Serialize};

/// 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Srgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Srgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, or `#RRGGBBAA` (ignoring alpha).
    pub fn from_hex(hex: &str) -> Result<Self> {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                let g = u8::from_str_radix(&s[1..2], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                let b = u8::from_str_radix(&s[2..3], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                Ok(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                })
            }
            6 | 8 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| ThemeError::InvalidHex(hex.to_string()))?;
                Ok(Self { r, g, b })
            }
            _ => Err(ThemeError::InvalidHex(hex.to_string())),
        }
    }

    /// Packs as `0xFFRRGGBB`.
    pub const fn to_argb(self) -> u32 {
        0xFF00_0000 | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Unpacks from `0xAARRGGBB`.
    pub const fn from_argb(argb: u32) -> Self {
        Self {
            r: ((argb >> 16) & 0xFF) as u8,
            g: ((argb >> 8) & 0xFF) as u8,
            b: (argb & 0xFF) as u8,
        }
    }

    /// Formats as `#RRGGBB` uppercase.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Formats as `#RRGGBBAA` uppercase with alpha in `0.0..=1.0`.
    pub fn to_hex_alpha(self, alpha: f32) -> String {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, a)
    }

    /// Formats as CSS `rgba(r, g, b, a)`.
    pub fn to_css_rgba(self, alpha: f32) -> String {
        format!(
            "rgba({}, {}, {}, {:.3})",
            self.r,
            self.g,
            self.b,
            alpha.clamp(0.0, 1.0)
        )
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

    /// Converts to linear RGB (`0.0..=1.0`) using IEC 61966-2-1 EOTF.
    pub fn to_linear(self) -> LinearRgb {
        LinearRgb {
            r: srgb_channel_to_linear(self.r as f64 / 255.0),
            g: srgb_channel_to_linear(self.g as f64 / 255.0),
            b: srgb_channel_to_linear(self.b as f64 / 255.0),
        }
    }

    /// Encodes linear RGB back to 8-bit sRGB with clamping.
    pub fn from_linear(lin: LinearRgb) -> Self {
        Self {
            r: (linear_channel_to_srgb(lin.r).clamp(0.0, 1.0) * 255.0).round() as u8,
            g: (linear_channel_to_srgb(lin.g).clamp(0.0, 1.0) * 255.0).round() as u8,
            b: (linear_channel_to_srgb(lin.b).clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }

    /// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f64 {
        let lin = self.to_linear();
        0.2126 * lin.r + 0.7152 * lin.g + 0.0722 * lin.b
    }

    /// Linearly blends two colors in linear light space (physically accurate).
    pub fn blend_linear(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        let a = self.to_linear();
        let b = other.to_linear();
        Self::from_linear(LinearRgb {
            r: a.r + (b.r - a.r) * t,
            g: a.g + (b.g - a.g) * t,
            b: a.b + (b.b - a.b) * t,
        })
    }
}

/// Linearized RGB in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LinearRgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl LinearRgb {
    pub const fn new(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    pub fn in_srgb_gamut(self) -> bool {
        const EPS: f64 = 1e-4;
        self.r >= -EPS
            && self.r <= 1.0 + EPS
            && self.g >= -EPS
            && self.g <= 1.0 + EPS
            && self.b >= -EPS
            && self.b <= 1.0 + EPS
    }

    pub fn to_xyz(self) -> crate::color::xyz_lab::Xyz {
        let x = (0.41233895 * self.r + 0.35762064 * self.g + 0.18051042 * self.b) * 100.0;
        let y = (0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b) * 100.0;
        let z = (0.01932141 * self.r + 0.11916382 * self.g + 0.95034478 * self.b) * 100.0;
        crate::color::xyz_lab::Xyz { x, y, z }
    }

    pub fn from_xyz(xyz: crate::color::xyz_lab::Xyz) -> Self {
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

/// IEC 61966-2-1 sRGB -> Linear transfer function.
#[inline]
pub fn srgb_channel_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// IEC 61966-2-1 Linear -> sRGB transfer function.
#[inline]
pub fn linear_channel_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}
