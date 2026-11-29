//! Comprehensive integration test suite for `furryties-theme` covering:
//! - Exact CIE XYZ / Lab / Oklab / CIEDE2000 round-trips
//! - Exact CIE CAM16 forward/inverse + HCT gamut solver accuracy
//! - WCAG 2.1 contrast guarantees & APCA perceptual polarity
//! - Wu 3D quantizer + QuantizerWsmeans + Hue-Excitement SeedScorer on synthetic wallpapers
//! - All 7 Material Design 3 dynamic scheme variants & 3 contrast levels
//! - Liquid Glass optical presets, uniform interpolation, and all 11 theme exporters

use image::{DynamicImage, Rgba, RgbaImage};
use furryties_theme::color::{
    apca_contrast, contrast_ratio, delta_e_2000, Cam16, Hct, Lab, Oklab, Srgb, ViewingConditions,
    WcagLevel, Xyz,
};
use furryties_theme::export::{
    export_alacritty_toml, export_ansi_256_table, export_compositor_conf, export_css,
    export_design_tokens_json, export_foot_ini, export_gtk4_css, export_json, export_kitty_conf,
    export_neovim_lua, export_furryties_term_toml, export_osc_sequences, export_qt_colors,
    export_starship_toml, export_waybar_css, write_full_theme_bundle,
};
use furryties_theme::glass::{
    compute_glass_uniforms, compute_glass_uniforms_with_preset, interpolate_glass_uniforms,
    GlassPreset,
};
use furryties_theme::palette::{
    blend_cam16_ucs, harmonize_toward, oklab_gradient, ContrastLevel, SchemeConfig, SchemeVariant,
    ThemeScheme, TonalPalette, EXTENDED_TONE_STOPS, TONE_STOPS,
};
use furryties_theme::quantize::{
    extract_seed_from_image, extract_top_seeds_from_image, quantize_image, ScoreConfig,
};
use furryties_theme::{
    glass_uniforms_from_hex, hex_to_hct, theme_from_dynamic_image, theme_from_hex,
    theme_from_hex_configured,
};

#[test]
fn srgb_xyz_lab_oklab_roundtrip_and_ciede2000() {
    let samples = [
        "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#6750A4", "#00BFA5", "#FF6D00",
        "#E91E63", "#37474F",
    ];
    for hex in samples {
        let c = Srgb::from_hex(hex).expect("valid hex");
        let rt_xyz = Xyz::from_srgb(c).to_srgb();
        let rt_lab = Lab::from_srgb(c).to_srgb();
        let rt_ok = Oklab::from_srgb(c).to_srgb();

        assert!((c.r as i16 - rt_xyz.r as i16).abs() <= 1, "XYZ R drift for {hex}");
        assert!((c.g as i16 - rt_xyz.g as i16).abs() <= 1, "XYZ G drift for {hex}");
        assert!((c.b as i16 - rt_xyz.b as i16).abs() <= 1, "XYZ B drift for {hex}");

        assert!((c.r as i16 - rt_lab.r as i16).abs() <= 1, "Lab R drift for {hex}");
        assert!((c.g as i16 - rt_lab.g as i16).abs() <= 1, "Lab G drift for {hex}");
        assert!((c.b as i16 - rt_lab.b as i16).abs() <= 1, "Lab B drift for {hex}");

        assert!((c.r as i16 - rt_ok.r as i16).abs() <= 2, "Oklab R drift for {hex}");
        assert!((c.g as i16 - rt_ok.g as i16).abs() <= 2, "Oklab G drift for {hex}");
        assert!((c.b as i16 - rt_ok.b as i16).abs() <= 2, "Oklab B drift for {hex}");

        let d0 = delta_e_2000(Lab::from_srgb(c), Lab::from_srgb(c));
        assert!(d0.abs() < 1e-9, "self CIEDE2000 must be 0");
    }

    let de = delta_e_2000(
        Lab::from_srgb(Srgb::from_hex("#6750A4").unwrap()),
        Lab::from_srgb(Srgb::from_hex("#00BFA5").unwrap()),
    );
    assert!(de > 35.0, "distinct hues must have large CIEDE2000: {de}");
}

#[test]
fn cam16_and_hct_solver_preserve_tone_and_hue() {
    let vc = ViewingConditions::srgb();
    let seed = Srgb::from_hex("#3F51B5").unwrap();
    let cam = Cam16::from_srgb(seed);
    let xyz_back = Cam16::to_xyz_from_jch(cam.j, cam.chroma, cam.hue, &vc);
    let srgb_back = xyz_back.to_srgb();
    assert!((seed.r as i16 - srgb_back.r as i16).abs() <= 2);
    assert!((seed.g as i16 - srgb_back.g as i16).abs() <= 2);
    assert!((seed.b as i16 - srgb_back.b as i16).abs() <= 2);

    // HCT solver must match target CIE L* tone within +-1.5 across the entire ramp.
    for hue in [15.0, 95.0, 175.0, 255.0, 320.0] {
        for tone in [10.0, 30.0, 50.0, 70.0, 90.0] {
            let solved = Hct::new(hue, 48.0, tone).to_srgb();
            let measured = Hct::from_srgb(solved);
            assert!(
                (measured.tone - tone).abs() <= 1.5,
                "HCT tone error at hue={hue}, target={tone}, got={}",
                measured.tone
            );
        }
    }

    let hct = hex_to_hct("#6750A4").unwrap();
    assert!(hct.chroma > 30.0);
}

#[test]
fn tonal_palette_monotonic_luminance_and_extended_stops() {
    let pal = TonalPalette::from_srgb(Srgb::from_hex("#009688").unwrap());
    assert_eq!(pal.classic_stops().len(), TONE_STOPS.len());
    assert_eq!(pal.extended_stops().len(), EXTENDED_TONE_STOPS.len());
    assert_eq!(pal.tone(0), Srgb::BLACK);
    assert_eq!(pal.tone(100), Srgb::WHITE);

    let mut prev_lum = -1.0_f64;
    for &stop in &EXTENDED_TONE_STOPS {
        let lum = pal.tone(stop).relative_luminance();
        assert!(
            lum + 1e-4 >= prev_lum,
            "tone {stop} luminance {lum} regressed below {prev_lum}"
        );
        prev_lum = lum;
    }
}

#[test]
fn all_seven_scheme_variants_enforce_wcag_contrast_in_dark_and_light() {
    let seed = Srgb::from_hex("#7C4DFF").unwrap();
    let variants = [
        SchemeVariant::TonalSpot,
        SchemeVariant::Vibrant,
        SchemeVariant::Expressive,
        SchemeVariant::Fidelity,
        SchemeVariant::Monochrome,
        SchemeVariant::Content,
        SchemeVariant::Rainbow,
    ];

    for variant in variants {
        for dark_mode in [true, false] {
            for contrast in [
                ContrastLevel::Standard,
                ContrastLevel::Medium,
                ContrastLevel::High,
            ] {
                let scheme = ThemeScheme::from_seed_with_config(
                    seed,
                    SchemeConfig {
                        dark_mode,
                        variant,
                        contrast,
                    },
                );
                let min_req = contrast.wcag_level().min_ratio() - 0.05;
                let t = &scheme.tokens;

                assert!(
                    contrast_ratio(t.on_primary, t.primary) >= min_req,
                    "on_primary contrast fail ({variant}, dark={dark_mode}, {contrast:?})"
                );
                assert!(
                    contrast_ratio(t.on_surface, t.surface) >= min_req,
                    "on_surface contrast fail ({variant}, dark={dark_mode}, {contrast:?})"
                );
                assert!(
                    contrast_ratio(t.on_primary_container, t.primary_container) >= min_req,
                    "on_primary_container contrast fail ({variant}, dark={dark_mode}, {contrast:?})"
                );
                assert!(
                    contrast_ratio(t.on_error, t.error) >= min_req,
                    "on_error contrast fail ({variant}, dark={dark_mode}, {contrast:?})"
                );

                // APCA must have opposite signs for dark vs light surfaces.
                let lc = apca_contrast(t.on_surface, t.surface);
                if dark_mode {
                    assert!(lc < -55.0, "dark mode APCA should be strongly negative: {lc}");
                } else {
                    assert!(lc > 55.0, "light mode APCA should be strongly positive: {lc}");
                }
            }
        }
    }

    // Monochrome variant must yield near-zero chroma on primary.
    let mono = ThemeScheme::from_seed_with_config(
        seed,
        SchemeConfig {
            dark_mode: true,
            variant: SchemeVariant::Monochrome,
            contrast: ContrastLevel::Standard,
        },
    );
    let mp = mono.tokens.primary;
    assert!(
        (mp.r as i16 - mp.g as i16).abs() <= 1 && (mp.g as i16 - mp.b as i16).abs() <= 1,
        "Monochrome primary must be achromatic sRGB, got {mp:?}"
    );
}

#[test]
fn wu_wsmeans_and_seed_scorer_extract_diverse_wallpaper_seeds() {
    // Construct a 128x128 synthetic wallpaper with 3 bold chromatic quadrants + 1 dark obsidian quadrant.
    let mut img = RgbaImage::new(128, 128);
    for y in 0..128 {
        for x in 0..128 {
            let px = match (x < 64, y < 64) {
                (true, true) => Rgba([32, 188, 224, 255]),   // vibrant cyan
                (false, true) => Rgba([228, 68, 118, 255]),  // vivid magenta-red
                (true, false) => Rgba([244, 178, 38, 255]),  // warm amber
                (false, false) => Rgba([16, 18, 24, 255]),   // obsidian dark neutral
            };
            img.put_pixel(x, y, px);
        }
    }
    let dyn_img = DynamicImage::ImageRgba8(img);
    let report = quantize_image(&dyn_img, 64, &ScoreConfig::default());
    assert_eq!(report.sampled_pixels, 128 * 128);
    assert!(!report.clusters.is_empty());
    assert!(
        report.ranked_seeds.len() >= 3,
        "expected >= 3 diverse chromatic seeds, got {}",
        report.ranked_seeds.len()
    );

    let top = extract_top_seeds_from_image(&dyn_img, 4);
    assert!(!top.is_empty());
    let primary = extract_seed_from_image(&dyn_img);
    assert!(Hct::from_srgb(primary).chroma > 20.0);

    let tokens = theme_from_dynamic_image(&dyn_img, true);
    assert!(tokens.dark_mode);
    assert!(tokens.primary.starts_with('#'));
}

#[test]
fn harmonization_oklab_gradients_and_glass_presets() {
    let seed = Srgb::from_hex("#00ACC1").unwrap();
    let red = Srgb::from_hex("#E53935").unwrap();
    let harmonized = harmonize_toward(red, seed, 15.0);
    assert_ne!(harmonized, red);

    let blended = blend_cam16_ucs(seed, red, 0.5);
    assert_ne!(blended, seed);
    assert_ne!(blended, red);

    let grad = oklab_gradient(seed, red, 5);
    assert_eq!(grad.len(), 5);
    assert_eq!(grad[0], seed);
    assert_eq!(grad[4], red);

    let scheme = ThemeScheme::from_seed(seed, true);
    let u_dark = compute_glass_uniforms(&scheme);
    let u_light = glass_uniforms_from_hex("#00ACC1", false).unwrap();
    let mid = interpolate_glass_uniforms(&u_dark, &u_light, 0.5);
    assert!((mid.blur_radius - 0.5 * (u_dark.blur_radius + u_light.blur_radius)).abs() < 1e-4);

    for &preset in GlassPreset::all() {
        let ext = compute_glass_uniforms_with_preset(&scheme, preset);
        assert!(ext.base.tint_rgba[3] > 0.0 && ext.base.tint_rgba[3] <= 1.0);
        assert!(ext.kawase_passes >= 2);
    }

    let configured = theme_from_hex_configured(
        "#6750A4",
        true,
        SchemeVariant::Expressive,
        ContrastLevel::High,
        GlassPreset::GamingHud,
    )
    .unwrap();
    assert!((configured.glass.blur_radius - 10.0).abs() < 1e-3);
    assert_eq!(theme_from_hex("#6750A4", true).unwrap().seed_hex, "#6750A4");
    assert!(WcagLevel::Aaa.min_ratio() > WcagLevel::Aa.min_ratio());
}

#[test]
fn all_exporters_and_bundle_writer_produce_valid_outputs() {
    let scheme = ThemeScheme::from_seed(Srgb::from_hex("#7E57C2").unwrap(), true);

    let json_str = export_json(&scheme).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(parsed["schema"], "furryties-theme/v2");
    assert_eq!(parsed["ansi_16"].as_array().unwrap().len(), 16);

    let dtcg = export_design_tokens_json(&scheme).unwrap();
    let dtcg_val: serde_json::Value = serde_json::from_str(&dtcg).unwrap();
    assert_eq!(dtcg_val["furryties"]["color"]["primary"]["$type"], "color");

    assert!(export_css(&scheme).contains("--furryties-glass-blur:"));
    assert!(export_gtk4_css(&scheme).contains("@define-color accent_color"));
    assert!(export_qt_colors(&scheme).contains("[Colors:Window]"));
    assert!(export_furryties_term_toml(&scheme).contains("[colors.ansi]"));
    assert!(export_kitty_conf(&scheme).contains("color15 "));
    assert!(export_alacritty_toml(&scheme).contains("[colors.bright]"));
    assert!(export_foot_ini(&scheme).contains("bright7="));
    assert!(export_osc_sequences(&scheme).contains("\x1b]11;rgb:"));
    assert!(export_compositor_conf(&scheme).contains("$furryties_border_active"));
    assert!(export_waybar_css(&scheme).contains("@define-color furryties_primary"));
    assert!(export_neovim_lua(&scheme).contains("M.apply"));
    assert!(export_starship_toml(&scheme).contains("[palettes.furryties]"));

    let table256 = export_ansi_256_table(&scheme);
    assert_eq!(table256[0], scheme.ansi_16[0]);
    assert_eq!(table256[16], Srgb::BLACK);
    assert_eq!(table256[231], Srgb::WHITE);

    let tmp = std::env::temp_dir().join(format!("furryties-theme-test-{}", std::process::id()));
    let manifest = write_full_theme_bundle(&scheme, &tmp).unwrap();
    assert_eq!(manifest.files_written.len(), 11);
    for p in &manifest.files_written {
        assert!(p.exists(), "missing exported file {}", p.display());
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
