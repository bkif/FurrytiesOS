//! Integration tests verifying HCT perceptual accuracy, Wu quantization,
//! Dark/Light contrast polarity, and Liquid Glass uniform generation.

use furryties_theme::color_space::{Hct, Srgb};
use furryties_theme::export::{generate_ansi_256, to_css, to_json};
use furryties_theme::palette::ThemeScheme;
use furryties_theme::quantize::{extract_seed_from_image, quantize_wu};
use furryties_theme::{glass_uniforms_from_hex, theme_from_hex};

#[test]
fn hct_tone_monotonicity_across_all_13_stops() {
    let seed = Srgb::from_hex("#00B4D8").unwrap();
    let scheme = ThemeScheme::from_seed(seed, true);
    let mut prev_l = -1.0;
    for (&tone, &srgb) in &scheme.primary.tones {
        let l = srgb.to_linear().to_xyz().to_lab().l;
        assert!(
            l >= prev_l - 0.5,
            "tone {tone} lightness {l} regressed below {prev_l}"
        );
        prev_l = l;
    }
}

#[test]
fn dark_and_light_schemes_have_opposite_surface_luminance() {
    let dark = theme_from_hex("#6750A4", true).unwrap();
    let light = theme_from_hex("#6750A4", false).unwrap();
    let dark_l = Hct::from_srgb(Srgb::from_hex(&dark.surface).unwrap()).tone;
    let light_l = Hct::from_srgb(Srgb::from_hex(&light.surface).unwrap()).tone;
    assert!(dark_l < 20.0);
    assert!(light_l > 85.0);
}

#[test]
fn wu_quantizer_extracts_seed_from_synthetic_wallpaper() {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(256, 256, |x, y| {
        if (x + y) % 5 == 0 {
            image::Rgb([20, 22, 30])
        } else {
            image::Rgb([58, 134, 255])
        }
    }));
    let seed = extract_seed_from_image(&img);
    assert!(seed.b > 180);

    let clusters = quantize_wu(&[seed; 128], 16);
    assert!(!clusters.is_empty());
}

#[test]
fn glass_uniforms_and_exports_are_well_formed() {
    let u = glass_uniforms_from_hex("#E63946", true).unwrap();
    assert!(u.blur_radius >= 12.0);
    assert!(u.refraction_ior > 1.0);
    assert!(u.tint_rgba[3] >= 0.55 && u.tint_rgba[3] <= 0.78);

    let scheme = ThemeScheme::from_seed(Srgb::from_hex("#E63946").unwrap(), true);
    assert!(to_json(&scheme).unwrap().contains("#E63946"));
    assert!(to_css(&scheme).contains("--furryties-glass-blur:"));
    assert_eq!(generate_ansi_256(&scheme).len(), 256);
}
