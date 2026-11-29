//! Compatibility facade re-exporting all color science primitives from [`crate::color`].

pub use crate::color::cam16::{Cam16, ViewingConditions};
pub use crate::color::contrast::{
    apca_contrast, contrast_ratio, contrast_ratio_of_tones, darker_tone, ensure_accessible_pair,
    lighter_tone, solve_accessible_tone, WcagLevel,
};
pub use crate::color::hct::{Hct, HctSolver};
pub use crate::color::srgb::{
    linear_channel_to_srgb, srgb_channel_to_linear, LinearRgb, Srgb,
};
pub use crate::color::xyz_lab::{
    delta_e_2000, delta_e_76, lstar_to_y, y_to_lstar, Lab, Lch, Oklab, Xyz, D65_WHITE,
};
