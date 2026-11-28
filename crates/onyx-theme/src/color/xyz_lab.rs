//! CIE 1931 XYZ, CIE L*a*b*, CIE LCh, Oklab, and exact CIEDE2000 / CIE76
//! perceptual color-difference formulas.

use crate::color::srgb::{LinearRgb, Srgb};

/// Standard D65 white point in CIE XYZ (Y = 100.0).
pub const D65_WHITE: [f64; 3] = [95.047, 100.0, 108.883];

/// CIE 1931 XYZ tristimulus values (D65, Y in `0..100`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Xyz {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Xyz {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn from_srgb(c: Srgb) -> Self {
        c.to_linear().to_xyz()
    }

    pub fn to_srgb(self) -> Srgb {
        Srgb::from_linear(LinearRgb::from_xyz(self))
    }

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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

impl Lab {
    pub const fn new(l: f64, a: f64, b: f64) -> Self {
        Self { l, a, b }
    }

    pub fn from_srgb(c: Srgb) -> Self {
        c.to_linear().to_xyz().to_lab()
    }

    pub fn to_srgb(self) -> Srgb {
        Xyz::from_lab(self).to_srgb()
    }

    pub fn to_lch(self) -> Lch {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = self.b.atan2(self.a).to_degrees().rem_euclid(360.0);
        Lch { l: self.l, c, h }
    }

    pub fn delta_e_76(self, other: Self) -> f64 {
        delta_e_76(self, other)
    }

    pub fn delta_e_2000(self, other: Self) -> f64 {
        delta_e_2000(self, other)
    }
}

/// Cylindrical CIE L*C*h° color representation.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

impl Lch {
    pub fn to_lab(self) -> Lab {
        let rad = self.h.to_radians();
        Lab {
            l: self.l,
            a: self.c * rad.cos(),
            b: self.c * rad.sin(),
        }
    }
}

/// Björn Ottosson's Oklab perceptual color space for artifact-free gradients.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Oklab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

impl Oklab {
    pub fn from_linear(c: LinearRgb) -> Self {
        let l = 0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b;
        let m = 0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b;
        let s = 0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b;

        let l_ = l.cbrt();
        let m_ = m.cbrt();
        let s_ = s.cbrt();

        Self {
            l: 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
            a: 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
            b: 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
        }
    }

    pub fn to_linear(self) -> LinearRgb {
        let l_ = self.l + 0.3963377774 * self.a + 0.2158037573 * self.b;
        let m_ = self.l - 0.1055613458 * self.a - 0.0638541728 * self.b;
        let s_ = self.l - 0.0894841775 * self.a - 1.2914855480 * self.b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        LinearRgb {
            r: 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            g: -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            b: -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        }
    }

    pub fn from_srgb(c: Srgb) -> Self {
        Self::from_linear(c.to_linear())
    }

    pub fn to_srgb(self) -> Srgb {
        Srgb::from_linear(self.to_linear())
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            l: self.l + (other.l - self.l) * t,
            a: self.a + (other.a - self.a) * t,
            b: self.b + (other.b - self.b) * t,
        }
    }
}

/// Converts CIE L* (`0..=100`) to CIE XYZ Y luminance (`0..=100`).
pub fn lstar_to_y(lstar: f64) -> f64 {
    lab_f_inv((lstar + 16.0) / 116.0) * 100.0
}

/// Converts CIE XYZ Y luminance (`0..=100`) to CIE L* (`0..=100`).
pub fn y_to_lstar(y: f64) -> f64 {
    116.0 * lab_f(y / 100.0) - 16.0
}

#[inline]
pub fn lab_f(t: f64) -> f64 {
    const E: f64 = 216.0 / 24389.0;
    const K: f64 = 24389.0 / 27.0;
    if t > E {
        t.cbrt()
    } else {
        (K * t + 16.0) / 116.0
    }
}

#[inline]
pub fn lab_f_inv(ft: f64) -> f64 {
    const E: f64 = 216.0 / 24389.0;
    const K: f64 = 24389.0 / 27.0;
    let ft3 = ft * ft * ft;
    if ft3 > E {
        ft3
    } else {
        (116.0 * ft - 16.0) / K
    }
}

/// Euclidean CIE76 Delta-E distance in L*a*b* space.
pub fn delta_e_76(c1: Lab, c2: Lab) -> f64 {
    let dl = c1.l - c2.l;
    let da = c1.a - c2.a;
    let db = c1.b - c2.b;
    (dl * dl + da * da + db * db).sqrt()
}

/// Exact CIEDE2000 perceptual color difference formula (Sharma, Wu, Dalal 2005).
pub fn delta_e_2000(c1: Lab, c2: Lab) -> f64 {
    let c1_star = (c1.a * c1.a + c1.b * c1.b).sqrt();
    let c2_star = (c2.a * c2.a + c2.b * c2.b).sqrt();
    let c_bar = 0.5 * (c1_star + c2_star);
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());

    let a1_p = (1.0 + g) * c1.a;
    let a2_p = (1.0 + g) * c2.a;
    let c1_p = (a1_p * a1_p + c1.b * c1.b).sqrt();
    let c2_p = (a2_p * a2_p + c2.b * c2.b).sqrt();

    let h_prime = |b: f64, a_p: f64| -> f64 {
        if b.abs() < 1e-12 && a_p.abs() < 1e-12 {
            0.0
        } else {
            b.atan2(a_p).to_degrees().rem_euclid(360.0)
        }
    };
    let h1_p = h_prime(c1.b, a1_p);
    let h2_p = h_prime(c2.b, a2_p);

    let dl_p = c2.l - c1.l;
    let dc_p = c2_p - c1_p;

    let dh_p = if c1_p * c2_p == 0.0 {
        0.0
    } else {
        let diff = h2_p - h1_p;
        if diff.abs() <= 180.0 {
            diff
        } else if diff > 180.0 {
            diff - 360.0
        } else {
            diff + 360.0
        }
    };
    let big_dh_p = 2.0 * (c1_p * c2_p).sqrt() * (dh_p * 0.5).to_radians().sin();

    let l_bar_p = 0.5 * (c1.l + c2.l);
    let c_bar_p = 0.5 * (c1_p + c2_p);

    let h_bar_p = if c1_p * c2_p == 0.0 {
        h1_p + h2_p
    } else if (h1_p - h2_p).abs() <= 180.0 {
        0.5 * (h1_p + h2_p)
    } else if h1_p + h2_p < 360.0 {
        0.5 * (h1_p + h2_p + 360.0)
    } else {
        0.5 * (h1_p + h2_p - 360.0)
    };

    let t = 1.0 - 0.17 * (h_bar_p - 30.0).to_radians().cos()
        + 0.24 * (2.0 * h_bar_p).to_radians().cos()
        + 0.32 * (3.0 * h_bar_p + 6.0).to_radians().cos()
        - 0.20 * (4.0 * h_bar_p - 63.0).to_radians().cos();

    let d_theta = 30.0 * (-(((h_bar_p - 275.0) / 25.0).powi(2))).exp();
    let c_bar_p7 = c_bar_p.powi(7);
    let r_c = 2.0 * (c_bar_p7 / (c_bar_p7 + 25.0_f64.powi(7))).sqrt();

    let l_term = (l_bar_p - 50.0).powi(2);
    let s_l = 1.0 + (0.015 * l_term) / (20.0 + l_term).sqrt();
    let s_c = 1.0 + 0.045 * c_bar_p;
    let s_h = 1.0 + 0.015 * c_bar_p * t;
    let r_t = -(2.0 * d_theta).to_radians().sin() * r_c;

    let dl = dl_p / s_l;
    let dc = dc_p / s_c;
    let dh = big_dh_p / s_h;
    (dl * dl + dc * dc + dh * dh + r_t * dc * dh).max(0.0).sqrt()
}
