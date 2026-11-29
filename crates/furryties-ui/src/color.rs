//! Linear/sRGB conversions, premultiplied alpha blending, OKLab perceptual
//! interpolation, WCAG contrast calculations, and `LiquidGlassMaterial` presets.

use crate::math::ColorRGBA;
use furryties_ipc::types::LiquidGlassUniforms;
use serde::{Deserialize, Serialize};

/// Perceptual OKLab color space for smooth, hue-accurate UI transitions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
    pub alpha: f32,
}

impl Oklab {
    pub fn from_srgb(c: ColorRGBA) -> Self {
        let r = srgb_to_linear(c.r);
        let g = srgb_to_linear(c.g);
        let b = srgb_to_linear(c.b);

        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();

        Self {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
            alpha: c.a,
        }
    }

    pub fn to_srgb(self) -> ColorRGBA {
        let l_ = self.l + 0.3963377774 * self.a + 0.2158037573 * self.b;
        let m_ = self.l - 0.1055613458 * self.a - 0.0638541728 * self.b;
        let s_ = self.l - 0.0894841775 * self.a - 1.2914855480 * self.b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

        ColorRGBA::new(
            linear_to_srgb(r.clamp(0.0, 1.0)),
            linear_to_srgb(g.clamp(0.0, 1.0)),
            linear_to_srgb(b.clamp(0.0, 1.0)),
            self.alpha.clamp(0.0, 1.0),
        )
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            l: self.l + (other.l - self.l) * t,
            a: self.a + (other.a - self.a) * t,
            b: self.b + (other.b - self.b) * t,
            alpha: self.alpha + (other.alpha - self.alpha) * t,
        }
    }
}

/// Perceptually smooth OKLab interpolation between two sRGB colors.
pub fn lerp_oklab(a: ColorRGBA, b: ColorRGBA, t: f32) -> ColorRGBA {
    Oklab::from_srgb(a).lerp(Oklab::from_srgb(b), t).to_srgb()
}

/// Converts a single sRGB channel `[0, 1]` to linear light.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a single linear light channel `[0, 1]` to sRGB.
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Porter-Duff `source-over` alpha compositing (`src` over `dst`).
pub fn blend_source_over(src: ColorRGBA, dst: ColorRGBA) -> ColorRGBA {
    let out_a = src.a + dst.a * (1.0 - src.a);
    if out_a <= 1e-6 {
        return ColorRGBA::TRANSPARENT;
    }
    ColorRGBA::new(
        (src.r * src.a + dst.r * dst.a * (1.0 - src.a)) / out_a,
        (src.g * src.a + dst.g * dst.a * (1.0 - src.a)) / out_a,
        (src.b * src.a + dst.b * dst.a * (1.0 - src.a)) / out_a,
        out_a,
    )
}

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(c: ColorRGBA) -> f32 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

/// Computes WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
pub fn contrast_ratio(a: ColorRGBA, b: ColorRGBA) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Material descriptor for Liquid Glass surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LiquidGlassMaterial {
    pub tint: ColorRGBA,
    pub specular_rim: ColorRGBA,
    pub shadow: ColorRGBA,
    pub blur_radius: f32,
    pub refraction_ior: f32,
    pub chromatic_dispersion: f32,
    pub corner_radius: f32,
}

impl LiquidGlassMaterial {
    /// Deep obsidian refractive glass (FurrytiesOS default dark theme).
    pub const OBSIDIAN: Self = Self {
        tint: ColorRGBA::new(0.06, 0.07, 0.10, 0.68),
        specular_rim: ColorRGBA::new(1.0, 1.0, 1.0, 0.22),
        shadow: ColorRGBA::new(0.0, 0.0, 0.0, 0.48),
        blur_radius: 18.0,
        refraction_ior: 1.48,
        chromatic_dispersion: 0.0025,
        corner_radius: 14.0,
    };

    /// Frosted crystal glass (FurrytiesOS light theme).
    pub const CRYSTAL: Self = Self {
        tint: ColorRGBA::new(0.95, 0.96, 0.99, 0.72),
        specular_rim: ColorRGBA::new(1.0, 1.0, 1.0, 0.55),
        shadow: ColorRGBA::new(0.05, 0.06, 0.10, 0.16),
        blur_radius: 16.0,
        refraction_ior: 1.44,
        chromatic_dispersion: 0.0018,
        corner_radius: 14.0,
    };

    pub fn to_uniforms(self) -> LiquidGlassUniforms {
        LiquidGlassUniforms {
            tint_rgba: self.tint.to_array(),
            specular_rim_rgba: self.specular_rim.to_array(),
            shadow_rgba: self.shadow.to_array(),
            blur_radius: self.blur_radius,
            refraction_ior: self.refraction_ior,
            chromatic_offset: self.chromatic_dispersion,
            corner_radius: self.corner_radius,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_roundtrip_and_wcag_contrast() {
        let orig = ColorRGBA::from_hex("#6750A4", 1.0);
        let back = Oklab::from_srgb(orig).to_srgb();
        assert!((orig.r - back.r).abs() < 0.01);
        assert!((orig.g - back.g).abs() < 0.01);
        assert!((orig.b - back.b).abs() < 0.01);

        let ratio = contrast_ratio(ColorRGBA::WHITE, ColorRGBA::BLACK);
        assert!((ratio - 21.0).abs() < 0.01);
    }
}
