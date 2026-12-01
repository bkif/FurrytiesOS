//! Comprehensive integration tests for `furryties-settings`:
//! - Full 8-section schema defaults (Swiss-French `ch(fr)`, dark mode `#6750A4`, Dev-AI profile)
//! - Clamping & sanitization of out-of-range values
//! - Bidirectional `SettingsSnapshot` & `SettingsPatch` IPC conversion + structured diffing
//! - Atomic JSON persistence & v0 -> v1 legacy migration
//! - `GlassTuner` optical presets, custom updates, undo/redo history, and live Matugen HCT synthesis
//! - Instant fuzzy catalog search across all pages and keywords
//! - Liquid Glass `furryties-ui` rendering across all 8 pages, search overlay, and all `ServiceState` variants

use furryties_ipc::app_types::{GlassParamsUpdate, ServiceState, SettingValue, SettingsPatch};
use furryties_ipc::types::PerformanceProfile;
use furryties_settings::schema::{
    BluetoothAudioCodec, DnsProvider, MangoHudPreset, FurrytiesSettings, OutputConfig, OutputTransform,
    PipeWireLatencyProfile, VrrPolicy, CURRENT_SCHEMA_VERSION,
};
use furryties_settings::search::{search_settings, SettingsPage};
use furryties_settings::tuner::GlassTuner;
use furryties_settings::SettingsApp;
use furryties_ui::math::Vec2;
use uuid::Uuid;

#[test]
fn test_schema_defaults_sanitization_and_diff() {
    let mut cfg = FurrytiesSettings::default();
    assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(cfg.input.keymap.layout, "ch");
    assert_eq!(cfg.input.keymap.variant, "fr");
    assert_eq!(cfg.power.active_profile, PerformanceProfile::DevAi);
    assert!(cfg.appearance.dark_mode);
    assert_eq!(cfg.appearance.seed_hex, "#6750A4");
    assert_eq!(cfg.network.dns_provider, DnsProvider::Quad9Dot);
    assert_eq!(cfg.network.bluetooth_codec, BluetoothAudioCodec::Ldac);

    // Out-of-bounds clamping
    cfg.appearance.seed_hex = "not-a-color".into();
    cfg.appearance.glass.blur_radius = 999.0;
    cfg.appearance.glass.refraction_ior = 0.2;
    cfg.audio.output_volume_pct = 240.0;
    cfg.audio.allow_overamplification = false;
    cfg.power.battery_charge_limit_pct = 12;
    cfg.power.zram_algorithm = "invalid-algo".into();
    cfg.dev_ai.ai_context_tokens = 128;
    cfg.network.airplane_mode = true;
    cfg.sanitize();

    assert_eq!(cfg.appearance.seed_hex, "#6750A4");
    assert_eq!(cfg.appearance.glass.blur_radius, 64.0);
    assert_eq!(cfg.appearance.glass.refraction_ior, 1.0);
    assert_eq!(cfg.audio.output_volume_pct, 100.0);
    assert_eq!(cfg.power.battery_charge_limit_pct, 50);
    assert_eq!(cfg.power.zram_algorithm, "zstd");
    assert_eq!(cfg.dev_ai.ai_context_tokens, 1024);
    assert!(!cfg.network.wifi_enabled);
    assert!(!cfg.network.bluetooth_enabled);

    // Structured diffing between baseline and modified config
    let baseline = FurrytiesSettings::default();
    let diffs = baseline.diff(&cfg);
    assert!(diffs.iter().any(|d| d.section == "power" && d.key == "battery_charge_limit_pct"));
    assert!(diffs.iter().any(|d| d.section == "network" && d.key == "airplane_mode"));
}

#[test]
fn test_ipc_snapshot_patch_roundtrip_and_section_reset() {
    let mut cfg = FurrytiesSettings::default();

    let patch_power = SettingsPatch::new("power", true)
        .with_value("active_profile", "gaming")
        .with_value("zram_ram_fraction", 0.75_f64);
    assert!(cfg.apply_patch(&patch_power));
    assert_eq!(cfg.power.active_profile, PerformanceProfile::Gaming);
    assert_eq!(cfg.power.recommended_cpu_governor(), "performance");

    let patch_audio = SettingsPatch::new("audio", true)
        .with_value("latency_profile", "studio-low-latency")
        .with_value("output_volume_pct", 82.0_f64);
    assert!(cfg.apply_patch(&patch_audio));
    assert_eq!(cfg.audio.latency_profile, PipeWireLatencyProfile::StudioLowLatency);
    assert_eq!(cfg.audio.latency_profile.quantum(), 64);

    let patch_gaming = SettingsPatch::new("gaming", false)
        .with_value("gamescope_enabled", true)
        .with_value("gamescope_fps_limit", 144_i64)
        .with_value("mangohud_preset", "full-telemetry");
    assert!(cfg.apply_patch(&patch_gaming));
    assert_eq!(cfg.gaming.mangohud_preset, MangoHudPreset::FullTelemetry);
    let launch = cfg.gaming.build_launch_prefix();
    assert!(launch.contains("gamemoderun"));
    assert!(launch.contains("gamescope -f -U -r 144 --"));

    let snap = cfg.to_ipc_snapshot();
    assert_eq!(snap.profile, PerformanceProfile::Gaming);
    assert_eq!(snap.keymap.layout, "ch");
    assert_eq!(
        snap.sections["audio"].get("output_volume_pct"),
        Some(&SettingValue::Float(82.0))
    );

    let mut hydrated = FurrytiesSettings::default();
    hydrated.apply_snapshot(&snap);
    assert_eq!(hydrated.power.active_profile, PerformanceProfile::Gaming);
    assert_eq!(hydrated.audio.latency_profile, PipeWireLatencyProfile::StudioLowLatency);

    // Unknown section patch returns false
    assert!(!cfg.apply_patch(&SettingsPatch::new("nonexistent", false)));

    // Per-section reset restores only that section
    assert!(cfg.reset_section("power"));
    assert_eq!(cfg.power.active_profile, PerformanceProfile::DevAi);
    assert_eq!(cfg.audio.latency_profile, PipeWireLatencyProfile::StudioLowLatency);
}

#[test]
fn test_atomic_persistence_and_legacy_migration() {
    let tmp = std::env::temp_dir().join(format!("furryties-settings-{}.json", Uuid::new_v4()));
    let mut cfg = FurrytiesSettings::default();
    cfg.appearance.seed_hex = "#00A8E8".into();
    cfg.display.outputs.push(OutputConfig {
        name: "HDMI-A-1".into(),
        enabled: true,
        primary: false,
        width: 1920,
        height: 1080,
        refresh_hz: 120.0,
        scale: 1.0,
        pos_x: 2560,
        pos_y: 0,
        transform: OutputTransform::Rotate90,
        vrr: VrrPolicy::AlwaysOn,
        hdr_enabled: true,
        sdr_brightness_nits: 300,
    });
    cfg.save_to_file(&tmp).expect("atomic save");
    let loaded = FurrytiesSettings::load_from_file(&tmp).expect("load saved file");
    assert_eq!(loaded.appearance.seed_hex, "#00A8E8");
    assert_eq!(loaded.display.outputs.len(), 2);
    assert_eq!(loaded.display.outputs[1].logical_size(), (1080, 1920));
    let _ = std::fs::remove_file(&tmp);

    // Legacy v0 flat JSON migration
    let legacy_path = std::env::temp_dir().join(format!("furryties-settings-legacy-{}.json", Uuid::new_v4()));
    std::fs::write(
        &legacy_path,
        r##"{"dark_mode": false, "seed_hex": "#2E7D32", "profile": "silent", "keymap_layout": "us", "keymap_variant": ""}"##,
    )
    .unwrap();
    let migrated = FurrytiesSettings::load_from_file(&legacy_path).expect("legacy JSON should migrate");
    assert!(!migrated.appearance.dark_mode);
    assert_eq!(migrated.appearance.seed_hex, "#2E7D32");
    assert_eq!(migrated.power.active_profile, PerformanceProfile::Silent);
    assert_eq!(migrated.input.keymap.layout, "us");
    let _ = std::fs::remove_file(&legacy_path);
}

#[test]
fn test_glass_tuner_presets_undo_redo_and_hct_synthesis() {
    let mut tuner = GlassTuner::default();
    let mut appearance = FurrytiesSettings::default().appearance;
    let initial_blur = appearance.glass.blur_radius;

    let patch = tuner
        .apply_preset("deep-focus", &mut appearance)
        .expect("deep-focus preset exists");
    assert_eq!(patch.blur_radius, Some(36.0));
    assert_eq!(appearance.glass.blur_radius, 36.0);
    assert_eq!(tuner.active_preset, "deep-focus");

    tuner.apply_update(
        GlassParamsUpdate {
            blur_radius: Some(44.0),
            refraction_ior: Some(1.65),
            chromatic_offset: None,
            tint_alpha: None,
            corner_radius: None,
            rim_intensity: None,
            noise_grain: Some(0.05),
        },
        &mut appearance,
    );
    assert_eq!(appearance.glass.blur_radius, 44.0);
    assert_eq!(tuner.active_preset, "custom");

    // Undo restores deep-focus (36.0), second undo restores initial
    assert!(tuner.undo(&mut appearance).is_some());
    assert_eq!(appearance.glass.blur_radius, 36.0);
    assert!(tuner.undo(&mut appearance).is_some());
    assert_eq!(appearance.glass.blur_radius, initial_blur);

    // Redo moves forward again
    assert!(tuner.redo(&mut appearance).is_some());
    assert_eq!(appearance.glass.blur_radius, 36.0);

    // Synthesize live Matugen HCT tokens with custom Glass uniforms preserved
    let tokens = tuner.synthesize_live_theme(&appearance);
    assert!(tokens.primary.starts_with('#'));
    assert_eq!(tokens.glass.blur_radius, 36.0);
}

#[test]
fn test_fuzzy_settings_search_catalog() {
    let blur_hits = search_settings("blur");
    assert!(!blur_hits.is_empty());
    assert_eq!(blur_hits[0].entry.page, SettingsPage::Appearance);

    let keymap_hits = search_settings("ch keymap");
    assert!(!keymap_hits.is_empty());
    assert_eq!(keymap_hits[0].entry.page, SettingsPage::Keyboard);

    let vrr_hits = search_settings("vrr");
    assert!(!vrr_hits.is_empty());
    assert_eq!(vrr_hits[0].entry.page, SettingsPage::Displays);

    let ollama_hits = search_settings("ollama");
    assert!(!ollama_hits.is_empty());
    assert_eq!(ollama_hits[0].entry.page, SettingsPage::Profiles);

    let pw_hits = search_settings("pipewire latency");
    assert!(!pw_hits.is_empty());
    assert_eq!(pw_hits[0].entry.page, SettingsPage::Sound);

    assert!(search_settings("zzzzzz-nonexistent-setting").is_empty());
}

#[test]
fn test_settings_app_ui_renders_all_pages_search_and_states() {
    let tmp = std::env::temp_dir().join(format!("furryties-settings-app-{}.json", Uuid::new_v4()));
    let mut app = SettingsApp::new(&tmp);
    assert!(app.apply_glass_preset("ultra-clear").is_some());
    app.save().expect("save settings");

    for &page in SettingsPage::all() {
        app.navigate(page);
        let batch = app.render_frame(Vec2::new(1280.0, 820.0));
        assert!(!batch.commands.is_empty());
    }

    // Search overlay render (matching & empty)
    app.set_search("ollama");
    let batch_match = app.render_frame(Vec2::new(1280.0, 820.0));
    assert!(!batch_match.commands.is_empty());

    app.set_search("nonexistent-xyz");
    let batch_empty = app.render_frame(Vec2::new(1280.0, 820.0));
    assert!(!batch_empty.commands.is_empty());

    // All explicit ServiceState variants
    app.set_search("");
    for state in [
        ServiceState::Loading,
        ServiceState::Empty,
        ServiceState::Error("furrytiesd socket unreachable".into()),
        ServiceState::HardwareFallback {
            data: (),
            reason: "local config only".into(),
        },
        ServiceState::Ready(()),
    ] {
        app.ui.service_state = state;
        let batch = app.render_frame(Vec2::new(1024.0, 720.0));
        assert!(!batch.commands.is_empty());
    }

    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn test_wallpaper_discovery_and_one_click_matugen_switch() {
    let dir = std::env::temp_dir().join(format!("furryties-wp-dir-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create temp wallpaper dir");
    let wp_path = dir.join("default.png");
    let img = image::RgbaImage::from_pixel(16, 9, image::Rgba([0x28, 0x7A, 0xC6, 0xFF]));
    img.save(&wp_path).expect("save test wallpaper");

    let cfg_path = dir.join("settings.json");
    let mut app = SettingsApp::new(&cfg_path);
    app.settings.appearance.wallpaper_dir = dir.clone();

    let gallery = app.available_wallpapers();
    assert_eq!(gallery.len(), 1);
    assert_eq!((gallery[0].width, gallery[0].height), (16, 9));

    let action = format!("settings.wallpaper.select:{}", wp_path.display());
    let req = app.handle_action(&action).expect("wallpaper action emits IPC request");
    assert!(matches!(req, furryties_ipc::protocol::Request::SetWallpaper(ref p) if p == &wp_path));
    assert_eq!(app.settings.appearance.wallpaper.as_ref(), Some(&wp_path));
    assert_eq!(app.settings.appearance.wallpaper_mode, "image");
    assert!(app.theme.primary.starts_with('#'));

    // Live video wallpaper + sibling poster sidecar should show LIVE badge and skip sidecar duplicate
    let vid_path = dir.join("default.mp4");
    let poster_path = dir.join("default-poster.png");
    std::fs::write(&vid_path, b"mp4-placeholder").expect("write video stub");
    img.save(&poster_path).expect("save video poster");

    let gallery_with_video = app.available_wallpapers();
    assert_eq!(gallery_with_video.len(), 2);
    assert_eq!(gallery_with_video[0].label, "default.mp4");
    assert!(gallery_with_video[0].is_video);
    assert_eq!(gallery_with_video[0].badge.as_deref(), Some("LIVE"));
    assert_eq!(gallery_with_video[0].poster_path.as_deref(), Some(poster_path.as_path()));
    assert_eq!((gallery_with_video[0].width, gallery_with_video[0].height), (16, 9));

    let vid_action = format!("settings.wallpaper.select:{}", vid_path.display());
    let vid_req = app
        .handle_action(&vid_action)
        .expect("video wallpaper action emits IPC request");
    assert!(matches!(vid_req, furryties_ipc::protocol::Request::SetWallpaper(ref p) if p == &vid_path));
    assert_eq!(app.settings.appearance.wallpaper_mode, "video");

    // Video without a poster sidecar (and unreadable stub bytes) must never panic or invoke image decoder on video
    let unposted_vid = dir.join("clip-noposter.webm");
    std::fs::write(&unposted_vid, b"not-a-valid-video").expect("write stub webm");
    let gallery_unposted = app.available_wallpapers();
    let webm_entry = gallery_unposted
        .iter()
        .find(|t| t.label == "clip-noposter.webm")
        .expect("webm entry discovered");
    assert!(webm_entry.is_video);
    assert_eq!(webm_entry.badge.as_deref(), Some("LIVE"));
    assert_eq!((webm_entry.width, webm_entry.height), (0, 0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_lulu_pastel_live_wallpaper_gallery_and_hct_preset() {
    let dir = std::env::temp_dir().join(format!("furryties-lulu-wp-dir-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create temp wallpaper dir");

    let lulu_vid = dir.join("furryties-03.mp4");
    let lulu_poster = dir.join("furryties-03-poster.png");
    std::fs::write(&lulu_vid, b"lulu-mp4-stub").expect("write lulu mp4 stub");
    image::RgbaImage::from_pixel(32, 18, image::Rgba([0xE8, 0xA2, 0xB8, 0xFF]))
        .save(&lulu_poster)
        .expect("save lulu poster");

    let cfg_path = dir.join("settings.json");
    let mut app = SettingsApp::new(&cfg_path);
    app.settings.appearance.wallpaper_dir = dir.clone();

    let gallery = app.available_wallpapers();
    assert_eq!(gallery.len(), 1);
    let lulu_card = &gallery[0];
    assert_eq!(lulu_card.label, "Furryties Lulu Pastel");
    assert!(lulu_card.is_video);
    assert_eq!(lulu_card.badge.as_deref(), Some("LIVE"));
    assert_eq!(lulu_card.poster_path.as_deref(), Some(lulu_poster.as_path()));
    assert_eq!((lulu_card.width, lulu_card.height), (32, 18));
    assert_eq!(lulu_card.seed_hex.as_deref(), Some("#E8A2B8"));

    let (wp_req, theme_req) = app
        .select_wallpaper_ipc_requests(&lulu_vid)
        .expect("select lulu wallpaper with theme sync");
    assert_eq!(
        wp_req,
        furryties_ipc::protocol::Request::SetWallpaper(lulu_vid.clone())
    );
    assert_eq!(
        theme_req,
        Some(furryties_ipc::protocol::Request::ApplyTheme {
            wallpaper: Some(lulu_vid.clone()),
            seed_hex: Some("#E8A2B8".to_string()),
            dark_mode: true,
        })
    );
    assert_eq!(app.settings.appearance.wallpaper_mode, "video");
    assert_eq!(app.settings.appearance.seed_hex, "#E8A2B8");
    assert_eq!(app.theme.seed_hex, "#E8A2B8");

    let presets = furryties_settings::schema::builtin_wallpaper_presets();
    assert!(presets.iter().any(|p| p.id == "default" && p.is_live));
    assert!(presets.iter().any(|p| {
        p.id == "furryties-03"
            && p.display_name == "Furryties Lulu Pastel"
            && p.seed_hex.as_deref() == Some("#E8A2B8")
            && p.poster_path == std::path::PathBuf::from(furryties_theme::LULU_PASTEL_POSTER_PATH)
    }));

    let _ = std::fs::remove_dir_all(&dir);
}

