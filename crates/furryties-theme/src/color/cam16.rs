//! Full CIE CAM16 color appearance model: viewing conditions, CAT16 forward &
//! inverse chromatic adaptation matrices, cone response compression, and full
//! forward (`from_xyz`) and inverse (`to_xyz`) appearance transforms.

use crate::color::srgb::Srgb;
use crate::color::xyz_lab::{lstar_to_y, Xyz, D65_WHITE};

/// CAT16 forward matrix (CIE XYZ -> sharpened RGB cone responses).
pub const CAT16_M: [[f64; 3]; 3] = [
    [0.401288, 0.650173, -0.051461],
    [-0.250268, 1.204414, 0.045854],
    [-0.002079, 0.048952, 0.953127],
];

/// Inverse CAT16 matrix (sharpened RGB cone responses -> CIE XYZ).
pub const CAT16_M_INV: [[f64; 3]; 3] = [
    [1.8620678550872327, -1.0112546305316843, 0.14918677544445175],
    [0.38752654323613717, 0.6214474419314755, -0.008973985167612518],
    [-0.015841498849333856, -0.03412293802851557, 1.0499644368778496],
];

/// CIE CAM16 viewing conditions (surround, adapting luminance, background L*, D65 white).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewingConditions {
    pub aw: f64,
    pub nbb: f64,
    pub ncb: f64,
    pub c: f64,
    pub nc: f64,
    pub n: f64,
    pub rgb_d: [f64; 3],
    pub fl: f64,
    pub fl_root: f64,
    pub z: f64,
}

impl ViewingConditions {
    /// Standard sRGB / Material Color Utilities CAM16 viewing conditions
    /// (`white = D65`, `L_A = (200/pi) * Y(50)/100`, `Y_b = 50% L*`, average surround `surround = 2.0`).
    pub fn srgb() -> Self {
        let adapting_luminance = (200.0 / std::f64::consts::PI) * lstar_to_y(50.0) / 100.0;
        Self::make(D65_WHITE, adapting_luminance, 50.0, 2.0, false)
    }

    /// Custom viewing conditions builder following CIE 248:2022 CAM16 equations.
    pub fn make(
        white_point: [f64; 3],
        adapting_luminance: f64,
        background_lstar: f64,
        surround: f64,
        discounting_illuminant: bool,
    ) -> Self {
        let bg_lstar = background_lstar.max(0.1);
        let r_w = CAT16_M[0][0] * white_point[0]
            + CAT16_M[0][1] * white_point[1]
            + CAT16_M[0][2] * white_point[2];
        let g_w = CAT16_M[1][0] * white_point[0]
            + CAT16_M[1][1] * white_point[1]
            + CAT16_M[1][2] * white_point[2];
        let b_w = CAT16_M[2][0] * white_point[0]
            + CAT16_M[2][1] * white_point[1]
            + CAT16_M[2][2] * white_point[2];

        let f = 0.8 + (surround / 10.0);
        let c = if f >= 0.9 {
            lerp(0.59, 0.69, (f - 0.9) * 10.0)
        } else {
            lerp(0.525, 0.59, (f - 0.8) * 10.0)
        };
        let mut d = if discounting_illuminant {
            1.0
        } else {
            f * (1.0 - (1.0 / 3.6) * ((-adapting_luminance - 42.0) / 92.0).exp())
        };
        d = d.clamp(0.0, 1.0);
        let nc = f;

        let rgb_d = [
            d * (100.0 / r_w) + 1.0 - d,
            d * (100.0 / g_w) + 1.0 - d,
            d * (100.0 / b_w) + 1.0 - d,
        ];

        let k = 1.0 / (5.0 * adapting_luminance + 1.0);
        let k4 = k * k * k * k;
        let k4_f = 1.0 - k4;
        let fl = k4 * adapting_luminance
            + 0.1 * k4_f * k4_f * (5.0 * adapting_luminance).cbrt();
        let n = lstar_to_y(bg_lstar) / white_point[1];
        let z = 1.48 + n.sqrt();
        let nbb = 0.725 / n.powf(0.2);
        let ncb = nbb;

        let rgb_a_factors = [
            (fl * rgb_d[0] * r_w / 100.0).powf(0.42),
            (fl * rgb_d[1] * g_w / 100.0).powf(0.42),
            (fl * rgb_d[2] * b_w / 100.0).powf(0.42),
        ];
        let rgb_a = [
            (400.0 * rgb_a_factors[0]) / (rgb_a_factors[0] + 27.13),
            (400.0 * rgb_a_factors[1]) / (rgb_a_factors[1] + 27.13),
            (400.0 * rgb_a_factors[2]) / (rgb_a_factors[2] + 27.13),
        ];
        let aw = (2.0 * rgb_a[0] + rgb_a[1] + 0.05 * rgb_a[2]) * nbb;

        Self {
            aw,
            nbb,
            ncb,
            c,
            nc,
            n,
            rgb_d,
            fl,
            fl_root: fl.powf(0.25),
            z,
        }
    }
}

impl Default for ViewingConditions {
    fn default() -> Self {
        Self::srgb()
    }
}

/// Complete CIE CAM16 perceptual appearance correlates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cam16 {
    /// Hue angle in `[0.0, 360.0)`.
    pub hue: f64,
    /// Chroma (`C >= 0.0`).
    pub chroma: f64,
    /// Lightness (`J in 0..=100`).
    pub j: f64,
    /// Brightness (`Q`).
    pub q: f64,
    /// Colorfulness (`M`).
    pub m: f64,
    /// Saturation (`s`).
    pub s: f64,
    /// CAM16-UCS lightness (`J*`).
    pub jstar: f64,
    /// CAM16-UCS opponent coordinate (`a*`).
    pub astar: f64,
    /// CAM16-UCS opponent coordinate (`b*`).
    pub bstar: f64,
}

impl Cam16 {
    pub fn from_srgb(c: Srgb) -> Self {
        Self::from_xyz(c.to_linear().to_xyz(), &ViewingConditions::srgb())
    }

    /// Forward CIE CAM16 transform from CIE XYZ under `vc`.
    pub fn from_xyz(xyz: Xyz, vc: &ViewingConditions) -> Self {
        let r_t = CAT16_M[0][0] * xyz.x + CAT16_M[0][1] * xyz.y + CAT16_M[0][2] * xyz.z;
        let g_t = CAT16_M[1][0] * xyz.x + CAT16_M[1][1] * xyz.y + CAT16_M[1][2] * xyz.z;
        let b_t = CAT16_M[2][0] * xyz.x + CAT16_M[2][1] * xyz.y + CAT16_M[2][2] * xyz.z;

        let r_d = vc.rgb_d[0] * r_t;
        let g_d = vc.rgb_d[1] * g_t;
        let b_d = vc.rgb_d[2] * b_t;

        let compress = |v: f64| -> f64 {
            let af = (vc.fl * v.abs() / 100.0).powf(0.42);
            v.signum() * 400.0 * af / (af + 27.13)
        };
        let r_a = compress(r_d);
        let g_a = compress(g_d);
        let b_a = compress(b_d);

        let a = (11.0 * r_a - 12.0 * g_a + b_a) / 11.0;
        let b = (r_a + g_a - 2.0 * b_a) / 9.0;
        let u = (20.0 * r_a + 20.0 * g_a + 21.0 * b_a) / 20.0;
        let p2 = (40.0 * r_a + 20.0 * g_a + b_a) / 20.0;

        let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
        let hue_rad = hue.to_radians();

        let ac = p2 * vc.nbb;
        let j = 100.0 * (ac / vc.aw).max(0.0).powf(vc.c * vc.z);
        let q = (4.0 / vc.c) * (j / 100.0).sqrt() * (vc.aw + 4.0) * vc.fl_root;

        let hue_prime = if hue < 20.14 { hue + 360.0 } else { hue };
        let e_hue = 0.25 * ((hue_prime.to_radians() + 2.0).cos() + 3.8);
        let p1 = (50000.0 / 13.0) * e_hue * vc.nc * vc.ncb;
        let t = (p1 * (a * a + b * b).sqrt()) / (u + 0.305);
        let alpha = t.powf(0.9) * (1.64 - 0.29_f64.powf(vc.n)).powf(0.73);
        let chroma = alpha * (j / 100.0).sqrt();
        let m = chroma * vc.fl_root;
        let s = 50.0 * ((alpha * vc.c) / (vc.aw + 4.0)).sqrt();

        // CAM16-UCS coordinates
        let jstar = (1.0 + 100.0 * 0.007) * j / (1.0 + 0.007 * j);
        let mstar = (1.0 / 0.0228) * (1.0 + 0.0228 * m).ln();
        let astar = mstar * hue_rad.cos();
        let bstar = mstar * hue_rad.sin();

        Self {
            hue,
            chroma,
            j,
            q,
            m,
            s,
            jstar,
            astar,
            bstar,
        }
    }

    /// Inverse CIE CAM16 transform from `(j, chroma, hue)` back to CIE XYZ.
    pub fn to_xyz_from_jch(j: f64, chroma: f64, hue: f64, vc: &ViewingConditions) -> Xyz {
        if j <= 1e-6 {
            return Xyz::default();
        }
        let alpha = if chroma <= 1e-9 {
            0.0
        } else {
            chroma / (j / 100.0).sqrt()
        };
        let t = (alpha / (1.64 - 0.29_f64.powf(vc.n)).powf(0.73)).powf(1.0 / 0.9);
        let h_rad = hue.to_radians();
        let e_hue = 0.25 * ((h_rad + 2.0).cos() + 3.8);
        let ac = vc.aw * (j / 100.0).powf(1.0 / (vc.c * vc.z));
        let p1 = e_hue * (50000.0 / 13.0) * vc.nc * vc.ncb;
        let p2 = ac / vc.nbb;

        let h_sin = h_rad.sin();
        let h_cos = h_rad.cos();

        let (a, b) = if t <= 1e-12 {
            (0.0, 0.0)
        } else {
            let gamma = 23.0 * (p2 + 0.305) * t / (23.0 * p1 + 11.0 * t * h_cos + 108.0 * t * h_sin);
            (gamma * h_cos, gamma * h_sin)
        };

        let r_a = (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0;
        let g_a = (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0;
        let b_a = (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0;

        let decompress = |v: f64| -> f64 {
            let base = (27.13 * v.abs()) / (400.0 - v.abs()).max(1e-6);
            v.signum() * (100.0 / vc.fl) * base.powf(1.0 / 0.42)
        };

        let r_c = decompress(r_a) / vc.rgb_d[0];
        let g_c = decompress(g_a) / vc.rgb_d[1];
        let b_c = decompress(b_a) / vc.rgb_d[2];

        Xyz {
            x: CAT16_M_INV[0][0] * r_c + CAT16_M_INV[0][1] * g_c + CAT16_M_INV[0][2] * b_c,
            y: CAT16_M_INV[1][0] * r_c + CAT16_M_INV[1][1] * g_c + CAT16_M_INV[1][2] * b_c,
            z: CAT16_M_INV[2][0] * r_c + CAT16_M_INV[2][1] * g_c + CAT16_M_INV[2][2] * b_c,
        }
    }

    /// Reconstructs a [`Cam16`] appearance from CAM16-UCS `(jstar, astar, bstar)` coordinates.
    pub fn from_ucs(jstar: f64, astar: f64, bstar: f64, vc: &ViewingConditions) -> Self {
        let mstar = (astar * astar + bstar * bstar).sqrt();
        let m = (0.0228 * mstar).exp_m1() / 0.0228;
        let hue = bstar.atan2(astar).to_degrees().rem_euclid(360.0);
        let j = jstar / (1.0 + (100.0 - jstar) * 0.007).max(1e-6);
        let chroma = if vc.fl_root > 1e-9 { m / vc.fl_root } else { 0.0 };
        let q = (4.0 / vc.c) * (j / 100.0).max(0.0).sqrt() * (vc.aw + 4.0) * vc.fl_root;
        let s = if q > 1e-9 {
            50.0 * ((m * vc.c) / (vc.aw + 4.0)).max(0.0).sqrt()
        } else {
            0.0
        };
        Self {
            hue,
            chroma,
            j,
            q,
            m,
            s,
            jstar,
            astar,
            bstar,
        }
    }

    pub fn to_xyz(self, vc: &ViewingConditions) -> Xyz {
        Self::to_xyz_from_jch(self.j, self.chroma, self.hue, vc)
    }

    /// Euclidean distance in CAM16-UCS (`Delta-E CAM16-UCS`).
    pub fn distance(self, other: Self) -> f64 {
        let dj = self.jstar - other.jstar;
        let da = self.astar - other.astar;
        let db = self.bstar - other.bstar;
        let d_e_prime = (dj * dj + da * da + db * db).sqrt();
        1.41 * d_e_prime.powf(0.63)
    }
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
