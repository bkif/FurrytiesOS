//! Integration tests for `furryties-shell` subsystems: TopBar, Dock magnification &
//! running sync, Control Center panels, Launcher (fuzzy, calc, units, clipboard,
//! plugins), Notification rules/toasts/drawer, OSD, Alt+Tab switcher, LockScreen,
//! Wallpaper UV crops, SurfaceManager hit-testing, and ShellState composition.

use furryties_ipc::protocol::{CompositorAction, Event, Request};
use furryties_ipc::types::{
    AudioState, BluetoothDevice, BluetoothState, NetworkState, NotificationPayload,
    NotificationUrgency, PerformanceProfile, SystemStatus, WifiNetwork, WindowInfo,
    WorkspaceSnapshot,
};
use furryties_shell::control_center::ControlCenterTab;
use furryties_shell::dock::DockClickOutcome;
use furryties_shell::launcher::calc::{eval_expr, evaluate_query};
use furryties_shell::launcher::desktop_index::{parse_desktop_file, DesktopIndex};
use furryties_shell::launcher::fuzzy::fuzzy_match;
use furryties_shell::launcher::plugins::PluginAction;
use furryties_shell::lockscreen::AuthState;
use furryties_shell::notifications::rules::{NotificationRule, RuleAction};
use furryties_shell::osd::OsdKind;
use furryties_shell::shell_state::{ShellEffect, ShellServiceState, ShellState};
use furryties_shell::surface_manager::{KeyboardMode, SurfaceRole};
use furryties_shell::switcher::SwitcherScope;
use furryties_shell::topbar::clock::{calendar_month_grid, PomodoroPhase};
use furryties_shell::topbar::media::{MediaCommand, MediaPlayerState, PlaybackStatus};
use furryties_shell::topbar::tray::{TrayItem, TrayStatus};
use furryties_shell::wallpaper::{WallpaperFit, WallpaperSurface};
use furryties_ui::math::Vec2;
use furryties_ui::renderer::pipeline::RenderBatch;
use std::path::PathBuf;

fn sample_workspaces() -> Vec<WorkspaceSnapshot> {
    vec![
        WorkspaceSnapshot {
            id: 1,
            name: "1".into(),
            active: true,
            layout: "bsp".into(),
            windows: vec![
                WindowInfo {
                    id: 101,
                    app_id: "furryties-term".into(),
                    title: "zsh — ~/furryties-os".into(),
                    workspace_id: 1,
                    focused: true,
                    floating: false,
                    fullscreen: false,
                    x: 12,
                    y: 48,
                    width: 940,
                    height: 960,
                },
                WindowInfo {
                    id: 102,
                    app_id: "firefox".into(),
                    title: "Rust Docs".into(),
                    workspace_id: 1,
                    focused: false,
                    floating: false,
                    fullscreen: false,
                    x: 960,
                    y: 48,
                    width: 940,
                    height: 960,
                },
            ],
        },
        WorkspaceSnapshot {
            id: 2,
            name: "2".into(),
            active: false,
            layout: "master-stack".into(),
            windows: vec![WindowInfo {
                id: 201,
                app_id: "furryties-code".into(),
                title: "main.rs — furryties-shell".into(),
                workspace_id: 2,
                focused: false,
                floating: false,
                fullscreen: false,
                x: 0,
                y: 48,
                width: 1920,
                height: 960,
            }],
        },
    ]
}

#[test]
fn topbar_workspaces_tray_media_and_clock_calendar() {
    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    let mut status = SystemStatus::default();
    status.metrics.cpu.total_usage_percent = 42.0;
    status.metrics.memory.total_kib = 32_000_000;
    status.metrics.memory.used_kib = 16_000_000;
    status.metrics.gpu.utilization_percent = 65.0;
    status.metrics.gpu.temperature_c = 84.0;
    status.workspaces = sample_workspaces();
    shell.apply_initial_status(status);

    assert_eq!(shell.service_state, ShellServiceState::Ready);
    assert!(shell.topbar.telemetry.thermal_warning());
    assert_eq!(shell.topbar.workspaces.active_layout_label, "BSP");

    // Register tray icon
    let mut tray_item = TrayItem::new(":1.42/StatusNotifierItem", "discord", "Discord");
    tray_item.status = TrayStatus::NeedsAttention;
    tray_item.badge_count = 3;
    shell.topbar.tray.register(tray_item);
    assert_eq!(shell.topbar.tray.visible_items().len(), 1);

    // Media capsule interpolation
    shell.topbar.media.upsert_player(MediaPlayerState {
        bus_name: "org.mpris.MediaPlayer2.spotify".into(),
        identity: "Spotify".into(),
        title: "Liquid Glass".into(),
        artist: "Furryties Synth".into(),
        album: "Alpine".into(),
        status: PlaybackStatus::Playing,
        position_secs: 10.0,
        duration_secs: 200.0,
        can_next: true,
        can_prev: true,
        volume: 0.9,
    });
    shell.topbar.step(2.0);
    assert!((shell.topbar.media.active().unwrap().position_secs - 12.0).abs() < 1e-4);
    assert!(shell.topbar.media.apply_command(MediaCommand::PlayPause));
    assert_eq!(
        shell.topbar.media.active().unwrap().status,
        PlaybackStatus::Paused
    );

    // Pomodoro & ISO calendar grid
    shell.topbar.clock.pomodoro.focus_duration_secs = 5.0;
    shell.topbar.clock.pomodoro.start_focus();
    let transitioned = shell.topbar.clock.pomodoro.tick(6.0);
    assert_eq!(transitioned, Some(PomodoroPhase::ShortBreak));
    let grid = calendar_month_grid(2026, 11);
    assert_eq!(grid.len(), 6);
    assert!(grid.iter().all(|row| row.len() == 7));
}

#[test]
fn dock_magnification_running_window_sync_and_activation() {
    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    let ws = sample_workspaces();
    shell.dock.sync_workspaces(&ws);

    // firefox is unpinned -> added as ephemeral; furryties-term is pinned & running.
    let term_idx = shell
        .dock
        .items
        .iter()
        .position(|i| i.app_id == "furryties-term")
        .unwrap();
    assert!(shell.dock.items[term_idx].is_running());
    assert!(shell.dock.items.iter().any(|i| i.app_id == "firefox" && !i.pinned));

    // Clicking running furryties-term focuses window 101; clicking non-running furryties-files launches it.
    assert_eq!(
        shell.dock.activate(term_idx, None),
        Some(DockClickOutcome::FocusWindow(101))
    );
    let files_idx = shell
        .dock
        .items
        .iter()
        .position(|i| i.app_id == "furryties-files")
        .unwrap();
    assert_eq!(
        shell.dock.activate(files_idx, None),
        Some(DockClickOutcome::Launch(vec!["furryties-files".into()]))
    );

    // Parabolic hover magnification settles near 1.45x
    shell.dock.set_hover(Some(term_idx));
    for _ in 0..120 {
        shell.dock.step_for_viewport(1920.0, 1.0 / 60.0);
    }
    assert!((shell.dock.items[term_idx].motion.scale.value - 1.45).abs() < 0.03);
}

#[test]
fn launcher_fuzzy_calc_units_clipboard_and_plugins() {
    // Scientific calculator & unit conversions
    assert_eq!(eval_expr("(2 + 3) * 4 ^ 2"), Some(80.0));
    assert_eq!(eval_expr("0xff + 0b1010"), Some(265.0));
    assert!((eval_expr("sqrt(144) + sin(0)").unwrap() - 12.0).abs() < 1e-9);
    let temp = evaluate_query("100 c to f").unwrap();
    assert!((temp.value - 212.0).abs() < 1e-6);
    let storage = evaluate_query("2 gib to mib").unwrap();
    assert!((storage.value - 2048.0).abs() < 1e-6);

    // Desktop file parser + frecency ranking
    let entry = parse_desktop_file(
        "furryties-term",
        "[Desktop Entry]\nName=Furryties Terminal\nExec=furryties-term %U\nKeywords=shell;tty;\n",
    )
    .unwrap();
    assert_eq!(entry.exec, "furryties-term");
    assert_eq!(entry.keywords, vec!["shell", "tty"]);

    let mut idx = DesktopIndex::new();
    idx.ensure_furryties_defaults();
    idx.record_launch("furryties-code");
    let hits = idx.search("fc", 5);
    assert!(!hits.is_empty());
    assert!(fuzzy_match("ft", "Furryties Terminal").unwrap().score > 0);

    // Unified launcher plugins & clipboard password-manager redaction
    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    shell.status.workspaces = sample_workspaces();
    assert!(shell
        .launcher
        .clipboard
        .push_text("super-secret", "KeePassXC")
        .is_none());
    assert!(shell
        .launcher
        .clipboard
        .push_text("cargo test --workspace", "furryties-term")
        .is_some());

    shell.launcher.open();
    shell.launcher.set_query(">gaming");
    let cmd_hits = shell.launcher.unified_results(&shell.status.workspaces, 5);
    assert_eq!(
        cmd_hits[0].action,
        PluginAction::SwitchProfile(PerformanceProfile::Gaming)
    );

    shell.launcher.set_query("@rust");
    let win_hits = shell.launcher.unified_results(&shell.status.workspaces, 5);
    assert_eq!(
        win_hits[0].action,
        PluginAction::FocusWindow {
            window_id: 102,
            workspace_id: 1
        }
    );

    shell.launcher.set_query("cb cargo");
    let clip_hits = shell.launcher.unified_results(&shell.status.workspaces, 5);
    assert_eq!(
        clip_hits[0].action,
        PluginAction::CopyText("cargo test --workspace".into())
    );
}

#[test]
fn control_center_notifications_osd_switcher_lockscreen_and_surfaces() {
    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    let mut status = SystemStatus::default();
    status.workspaces = sample_workspaces();
    status.network = NetworkState {
        connected: false,
        active_ssid: None,
        ip_address: None,
        interface: Some("wlan0".into()),
        rx_bytes_s: 0,
        tx_bytes_s: 0,
        available_wifi: vec![
            WifiNetwork {
                ssid: "Alpine-5G".into(),
                signal_strength: 88,
                secured: true,
                active: false,
            },
            WifiNetwork {
                ssid: "Guest-Open".into(),
                signal_strength: 45,
                secured: false,
                active: false,
            },
        ],
    };
    status.bluetooth = BluetoothState {
        powered: true,
        discovering: false,
        devices: vec![BluetoothDevice {
            address: "AA:BB:CC:11:22:33".into(),
            name: "Sony WH-1000XM5".into(),
            paired: true,
            connected: true,
            battery_percent: Some(85),
        }],
    };
    shell.apply_initial_status(status);

    // Control center Wi-Fi WPA validation & profile dispatch
    shell.control_center.expand_tab(ControlCenterTab::Wifi);
    shell.handle_ui_action("wifi:select:Alpine-5G");
    shell.control_center.wifi.password_input = "short".into();
    assert!(shell.control_center.wifi.submit_password().is_err());
    shell.control_center.wifi.password_input = "FurrytiesAlpine2026!".into();
    let wifi_req = shell.control_center.wifi.submit_password().unwrap();
    assert!(matches!(wifi_req, Request::ConnectWifi { ref ssid, .. } if ssid == "Alpine-5G"));

    shell.handle_ui_action("profile:gaming");
    let effects = shell.drain_effects();
    assert_eq!(
        effects,
        vec![ShellEffect::SendDaemonRequest(Request::SetProfile(
            PerformanceProfile::Gaming
        ))]
    );

    // Notification rules + DND bypass for critical alerts
    shell.notifications.rules.add_rule(NotificationRule {
        name: "Mute noisy chat".into(),
        app_contains: Some("slack".into()),
        title_contains: None,
        min_urgency: None,
        action: RuleAction::Silent,
        enabled: true,
    });
    shell.notifications.toggle_dnd();
    shell
        .notifications
        .push(NotificationPayload::new("Slack", "Ping", "hello"));
    assert_eq!(shell.notifications.toasts.toasts.len(), 0);
    assert_eq!(shell.notifications.drawer.history.len(), 1);

    let mut crit = NotificationPayload::new("furrytiesd", "GPU 92°C", "Thermal throttle warning");
    crit.urgency = NotificationUrgency::Critical;
    shell.notifications.push(crit);
    assert_eq!(shell.notifications.toasts.toasts.len(), 1);

    // Audio event triggers OSD
    shell.handle_ipc_event(Event::AudioChanged(AudioState {
        sink_name: "PipeWire Analog".into(),
        sink_volume: 1.2,
        sink_muted: false,
        ..Default::default()
    }));
    assert!(matches!(
        shell.osd.current,
        Some(OsdKind::Volume { level, muted: false }) if (level - 1.2).abs() < 1e-4
    ));

    // Alt+Tab switcher MRU order & commit
    shell.switcher.record_focus(101);
    shell.switcher.record_focus(201);
    shell.open_switcher(SwitcherScope::AllWorkspaces);
    assert_eq!(shell.switcher.selected().unwrap().id, 101);
    shell.commit_switcher();
    let sw_effects = shell.drain_effects();
    assert!(matches!(
        sw_effects.first(),
        Some(ShellEffect::SendCompositorRequest(Request::CompositorCommand(
            CompositorAction::SwitchWorkspace { id: 1 }
        )))
    ));

    // LockScreen verifier, progressive lockout, and surface exclusive keyboard grab
    shell.lockscreen.set_verifier_password("furryties-secret");
    shell.lock_session();
    let mut batch = RenderBatch::new();
    shell.step_and_render(1.0 / 60.0, &mut batch);
    assert_eq!(
        shell.surfaces.exclusive_keyboard_holder(),
        Some(SurfaceRole::LockScreen)
    );
    assert_eq!(
        shell.surfaces.surface(SurfaceRole::LockScreen).unwrap().keyboard,
        KeyboardMode::Exclusive
    );
    for _ in 0..5 {
        for ch in "wrong".chars() {
            shell.lockscreen.push_char(ch);
        }
        assert!(!shell.lockscreen.submit());
    }
    assert!(matches!(
        shell.lockscreen.auth_state,
        AuthState::LockedOut { .. }
    ));
    shell.lockscreen.step(10.0);
    for ch in "furryties-secret".chars() {
        shell.lockscreen.push_char(ch);
    }
    assert!(shell.lockscreen.submit());
    assert!(!shell.lockscreen.locked);

    // Render normal desktop frame & hit-test TopBar
    shell.step_and_render(1.0 / 60.0, &mut batch);
    assert!(!batch.commands.is_empty());
    assert_eq!(
        shell.surfaces.hit_test(Vec2::new(500.0, 20.0)),
        Some(SurfaceRole::TopBar)
    );

    // Wallpaper UV Fill & Fit crop math
    let mut wp = WallpaperSurface::new();
    wp.fit = WallpaperFit::Fill;
    wp.transition_to(PathBuf::from("/usr/share/backgrounds/furryties.png"));
    let crop = wp.compute_crop(3840.0, 1080.0, 1920.0, 1080.0);
    assert!((crop.u0 - 0.25).abs() < 1e-4 && (crop.u1 - 0.75).abs() < 1e-4);
}

#[test]
fn wallpaper_decode_rgba_and_missing_fallback() {
    let tmp_png = std::env::temp_dir().join(format!(
        "furryties-shell-wp-{}.png",
        uuid::Uuid::new_v4()
    ));
    let img = image::RgbaImage::from_pixel(4, 2, image::Rgba([0x40, 0x80, 0xC0, 0xFF]));
    img.save(&tmp_png).expect("write test wallpaper png");

    let mut wp = WallpaperSurface::new();
    wp.transition_to(tmp_png.clone());
    let decoded = wp.decoded.as_ref().expect("decoded test PNG wallpaper");
    assert_eq!((decoded.width, decoded.height), (4, 2));
    assert_eq!(decoded.rgba.len(), 4 * 2 * 4);
    assert!(!wp.procedural_fallback);

    let _ = std::fs::remove_file(&tmp_png);
}

#[test]
fn outputs_changed_resizes_shell_surfaces() {
    use furryties_ipc::compositor_types::DisplayOutput;

    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    shell.handle_ipc_event(Event::OutputsChanged(vec![DisplayOutput {
        name: "Virtual-1".into(),
        width: 1280,
        height: 720,
        refresh_hz: 60.0,
        scale: 1.25,
        focused: true,
    }]));

    assert_eq!(shell.surfaces.output_name, "Virtual-1");
    assert_eq!(shell.surfaces.output_width, 1280.0);
    assert_eq!(shell.surfaces.output_height, 720.0);
    assert!((shell.surfaces.scale_factor - 1.25).abs() < 1e-4);
    let wp = shell.surfaces.surface(SurfaceRole::Wallpaper).unwrap();
    assert_eq!((wp.bounds.width, wp.bounds.height), (1280.0, 720.0));
}
