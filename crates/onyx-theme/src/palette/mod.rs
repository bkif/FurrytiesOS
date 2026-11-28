//! Material Design 3 / Matugen HCT Tonal Palettes, Color Schemes, and Harmonization.
//!
//! Supports 24 extended surface/accent tone stops alongside the classic 13-stop scale,
//! 7 Material dynamic scheme variants (`TonalSpot`, `Vibrant`, `Expressive`, `Fidelity`,
//! `Monochrome`, `Content`, `Rainbow`), WCAG AA/AAA contrast levels, and CAM16
//! hue harmonization + Oklab gradient synthesis.

pub mod harmonize;
pub mod scheme;
pub mod tonal;

pub use harmonize::{
    analogous_hues, blend_cam16_ucs, complementary_hue, harmonize_toward, oklab_gradient,
    split_complementary_hues, triadic_hues, ColorHarmony,
};
pub use scheme::{
    ContrastLevel, SchemeConfig, SchemeVariant, SemanticTokens, ThemeScheme,
};
pub use tonal::{TonalPalette, EXTENDED_TONE_STOPS, TONE_STOPS};
