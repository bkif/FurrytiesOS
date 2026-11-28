//! Core color science modules: sRGB, CIE XYZ/Lab/CIEDE2000, exact CIE CAM16,
//! gamut-solving HCT, and WCAG 2.1 + APCA perceptual contrast solvers.

pub mod cam16;
pub mod contrast;
pub mod hct;
pub mod srgb;
pub mod xyz_lab;

pub use cam16::{Cam16, ViewingConditions};
pub use contrast::{
    apca_contrast, contrast_ratio, solve_accessible_tone, WcagLevel,
};
pub use hct::{Hct, HctSolver};
pub use srgb::{LinearRgb, Srgb};
pub use xyz_lab::{delta_e_2000, delta_e_76, Lab, Lch, Oklab, Xyz, D65_WHITE};
