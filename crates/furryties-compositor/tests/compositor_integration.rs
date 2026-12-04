//! Comprehensive integration test suite for `furryties-compositor` verifying:
//! - Persistent BSP tree insert/remove/resize/swap/rotate/equalize/directional neighbor
//! - Master-Stack multi-master & orientations + Monocle + Floating snap & scratchpads
//! - Multi-monitor OutputManager hotplug, fractional DPI, VRR gating, and Headless backend
//! - Wayland ext-session-lock fail-closed shield, ClipboardBroker MIME & secret filtering,
//!   DnD action negotiation, and zwlr_screencopy PPM capture
//! - Swiss-French `ch(fr)` QWERTZ XKB translation (AltGr + dead keys), Gestures, Pointer constraints
//! - Buffer-age DamageTracker, Z-ordered SceneGraph lock isolation, and full IPC dispatch

use furryties_compositor::backend::headless::HeadlessBackend;
use furryties_compositor::backend::output_manager::{DpmsState, OutputManager, VrrPolicy};
use furryties_compositor::backend::{BackendKind, OutputInfo};
use furryties_compositor::input::gestures::{GestureEvent, GestureRecognizer};
use furryties_compositor::input::pointer_constraints::{PointerAccelProfile, PointerState};
use furryties_compositor::input::xkb_ch_fr::{DeadKey, KeyboardLayout, TranslatedKey, XkbTranslator};
use furryties_compositor::ipc_bridge::dispatch_compositor_request;
use furryties_compositor::layout::bsp_tree::{BspTree, SplitAxis};
use furryties_compositor::layout::floating::{magnetic_snap, ResizeEdge, SnapZone};
use furryties_compositor::layout::master_stack::{
    layout_master_stack, layout_monocle, MasterOrientation, MasterStackConfig,
};
use furryties_compositor::render::damage::DamageTracker;
use furryties_compositor::state::FurrytiesCompositorState;
use furryties_compositor::wayland::clipboard::{ClipboardBroker, SelectionKind};
use furryties_compositor::wayland::dnd::{DndActions, DndSession};
use furryties_compositor::wayland::screencopy::{CaptureScope, ScreencopyManager};
use furryties_compositor::wayland::session_lock::{LockState, SessionLockManager};
use furryties_ipc::app_types::{GlassParamsUpdate, KeymapSpec};
use furryties_ipc::protocol::{CompositorAction, Direction, Request, Response};
use furryties_ui::math::{ColorRGBA, Rect, Vec2};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

#[test]
fn bsp_tree_directional_navigation_swap_resize_and_remove() {
    let work = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let mut tree = BspTree::new();
    tree.insert(1, None, work);
    tree.insert(2, Some(1), work);
    tree.insert(3, Some(2), work);
    assert_eq!(tree.window_count(), 3);

    let rects = tree.layout(work, 10.0);
    assert_eq!(rects.len(), 3);
    assert!(rects[&1].x < rects[&2].x);

    assert_eq!(tree.find_neighbor(1, Direction::Right, work, 10.0), Some(2));
    assert_eq!(tree.find_neighbor(2, Direction::Left, work, 10.0), Some(1));

    let before_w1 = rects[&1].width;
    assert!(tree.resize_window(1, SplitAxis::Vertical, 0.1));
    let after_w1 = tree.layout(work, 10.0)[&1].width;
    assert!(after_w1 > before_w1 + 50.0);

    assert!(tree.swap_windows(1, 2));
    assert!(tree.rotate_parent(3));
    tree.equalize();
    assert!(tree.remove(2));
    assert_eq!(tree.window_count(), 2);
}

#[test]
fn master_stack_monocle_and_floating_snap_engines() {
    let work = Rect::new(0.0, 40.0, 1920.0, 1040.0);
    let mut cfg = MasterStackConfig::default();
    cfg.adjust_ratio(0.10);
    cfg.orientation = MasterOrientation::Right;
    let ms = layout_master_stack(&[1, 2, 3], work, 8.0, cfg);
    assert!(ms[&1].x > ms[&2].x); // master on right

    let mono = layout_monocle(&[1, 2], work, 8.0);
    assert_eq!(mono[&1], mono[&2]);

    let zone = SnapZone::detect(Vec2::new(5.0, 500.0), work, 16.0);
    assert_eq!(zone, Some(SnapZone::LeftHalf));
    let snapped = zone.unwrap().rect_in(work, 8.0);
    assert!(snapped.width < work.width * 0.52);

    let edge = ResizeEdge::hit_test(Vec2::new(100.0, 100.0), Rect::new(100.0, 100.0, 300.0, 200.0), 8.0)
        .expect("top-left handle");
    assert!(edge.left && edge.top);
    let resized = edge.apply_delta(Rect::new(100.0, 100.0, 300.0, 200.0), 20.0, 10.0, 120.0, 80.0);
    assert_eq!(resized.x, 120.0);
    assert_eq!(resized.width, 280.0);

    let mag = magnetic_snap(Rect::new(14.0, 52.0, 400.0, 300.0), work, &[], 8.0, 12.0);
    assert_eq!(mag.x, 8.0);
    assert_eq!(mag.y, 48.0);
}

#[test]
fn xkb_swiss_french_qwertz_altgr_dead_keys_gestures_and_pointer_constraints() {
    let mut xkb = XkbTranslator::new(KeyboardLayout::ChFr);
    // Evdev 21 is 'z' on QWERTZ (vs 'y' on US QWERTY)
    assert_eq!(xkb.translate_evdev(21), TranslatedKey::Text("z".into()));
    assert_eq!(xkb.translate_evdev(44), TranslatedKey::Text("y".into()));
    // Evdev 39 is 'é' on ch(fr)
    assert_eq!(xkb.translate_evdev(39), TranslatedKey::Text("é".into()));
    // AltGr + 2 -> '@'
    xkb.modifiers.altgr = true;
    assert_eq!(xkb.translate_evdev(3), TranslatedKey::Text("@".into()));
    assert_eq!(xkb.translate_evdev(18), TranslatedKey::Text("€".into()));
    xkb.modifiers.altgr = false;

    // Dead circumflex (evdev 13) + 'e' (evdev 18) -> 'ê'
    assert_eq!(
        xkb.translate_evdev(13),
        TranslatedKey::PendingDeadKey(DeadKey::Circumflex)
    );
    assert_eq!(xkb.translate_evdev(18), TranslatedKey::Text("ê".into()));

    // 3-finger horizontal gesture switches workspace
    let mut gestures = GestureRecognizer::new();
    gestures.natural_scroll = false;
    gestures.begin_swipe(3);
    assert!(matches!(
        gestures.update_swipe(120.0, 4.0),
        Some(GestureEvent::WorkspaceScrub(_))
    ));
    assert_eq!(
        gestures.end_swipe(false),
        GestureEvent::Trigger(CompositorAction::SwitchWorkspace { id: 2 })
    );

    // Locked pointer freezes cursor while emitting raw relative deltas
    let mut ptr = PointerState::default();
    ptr.accel_profile = PointerAccelProfile::Flat;
    ptr.lock_to_window(7, Some(Vec2::new(500.0, 500.0)));
    let before = ptr.position;
    let (_, raw) = ptr.apply_relative_motion(14.0, -8.0, 0.008, Rect::new(0.0, 0.0, 1920.0, 1080.0));
    assert_eq!(ptr.position, before);
    assert_eq!(raw, Vec2::new(14.0, -8.0));
    ptr.clear_constraint_for_window(7);
    assert_eq!(ptr.position, Vec2::new(500.0, 500.0));
}

#[test]
fn output_manager_session_lock_clipboard_dnd_and_screencopy() {
    let mut om = OutputManager::new(OutputInfo {
        name: "DP-1".into(),
        width: 2560,
        height: 1440,
        refresh_mhz: 165_000,
        scale: 1.0,
    });
    om.add_output(
        &OutputInfo {
            name: "HDMI-A-1".into(),
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
            scale: 1.0,
        },
        false,
    );
    assert_eq!(om.combined_bounds().width, 4480.0);
    om.find_by_name_mut("DP-1").unwrap().vrr_policy = VrrPolicy::FullscreenOnly;
    om.sync_vrr(true);
    assert!(om.primary().unwrap().vrr_active);
    om.set_all_dpms(DpmsState::Standby);
    assert_eq!(om.primary().unwrap().dpms, DpmsState::Standby);

    // Session lock fail-closed test
    let mut lock = SessionLockManager::new();
    lock.begin_lock(1234, &["DP-1".into()]).unwrap();
    lock.commit_surface("DP-1", 2560, 1440);
    assert_eq!(lock.state, LockState::Locked);
    lock.on_lock_client_disconnected(1234);
    assert_eq!(lock.state, LockState::FailClosedShield);
    assert!(lock.is_locked());
    lock.unlock(9999).unwrap();
    assert!(!lock.is_locked());

    // ClipboardBroker MIME & secret filtering
    let mut cb = ClipboardBroker::default();
    cb.set_text(SelectionKind::Clipboard, "furryties-code", "fn main() {}", false);
    cb.set_text(SelectionKind::Clipboard, "keepassxc", "super-secret-pw", true);
    assert_eq!(cb.history().len(), 1); // secret must NOT enter history
    let (mime, bytes) = cb
        .request_mime(SelectionKind::Clipboard, &["text/plain;charset=utf-8"])
        .unwrap();
    assert_eq!(mime, "text/plain;charset=utf-8");
    assert_eq!(bytes, b"super-secret-pw");

    // Drag-and-drop negotiation
    let mut dnd = DndSession::start(
        1,
        10,
        vec!["text/uri-list".into()],
        DndActions::COPY.union(DndActions::MOVE),
        Vec2::new(100.0, 100.0),
    );
    dnd.update_motion(Vec2::new(400.0, 300.0), Some(20));
    dnd.target_respond(Some("text/uri-list"), DndActions::MOVE, DndActions::MOVE);
    assert!(dnd.drop_now());
    assert_eq!(dnd.negotiated_action, DndActions::MOVE);

    // Headless framebuffer + Screencopy PPM crop
    let mut fb = HeadlessBackend::new("HEADLESS-1", 128, 128, 60_000);
    fb.clear(ColorRGBA::new(0.1, 0.2, 0.3, 1.0));
    fb.fill_rect(Rect::new(16.0, 16.0, 32.0, 32.0), ColorRGBA::new(1.0, 0.0, 0.0, 1.0));
    let mut sc = ScreencopyManager::new();
    sc.enqueue(
        "HEADLESS-1",
        CaptureScope::Region(Rect::new(16.0, 16.0, 32.0, 32.0)),
        false,
        false,
    );
    let frames = sc.fulfill_for_output("HEADLESS-1", &fb.framebuffer, 128, 128, |_| None);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].width, 32);
    let ppm = frames[0].to_ppm_bytes();
    assert!(ppm.starts_with(b"P6\n32 32\n255\n"));
}

#[tokio::test]
async fn compositor_state_damage_scene_isolation_and_ipc_dispatch() {
    let state = Arc::new(RwLock::new(FurrytiesCompositorState::new(
        BackendKind::Headless,
        OutputInfo::default(),
    )));
    let started = Instant::now();

    {
        let mut st = state.write().await;
        let w1 = st.map_window("furryties-term", "Terminal");
        let w2 = st.map_window("furryties-code", "Editor");
        st.step_animations(1.0);
        assert_eq!(st.focused_window, Some(w2));

        let mut dmg = DamageTracker::new(1920, 1080);
        let first = dmg.commit_frame(0);
        assert_eq!(first.len(), 1);
        dmg.add_glass_damage(Rect::new(100.0, 100.0, 200.0, 200.0), 16.0);
        let second = dmg.commit_frame(1);
        assert_eq!(second.len(), 1);
        assert!(second[0].width >= 232.0);

        // Lock screen strictly isolates client windows from scene batch
        st.apply_action(CompositorAction::LockSession);
        let (locked_batch, stats) = st.build_frame_batch();
        assert_eq!(stats.glass_panels, 1);
        assert_eq!(locked_batch.quad_instances.len(), 0);
        let _ = w1;
    }

    let (resp, _) = dispatch_compositor_request(&state, started, Request::GetOutputs).await;
    assert!(matches!(resp, Response::Outputs(v) if v.len() == 1));

    let (resp2, ev2) = dispatch_compositor_request(
        &state,
        started,
        Request::SetGlassParams(GlassParamsUpdate {
            blur_radius: Some(26.0),
            refraction_ior: Some(1.52),
            chromatic_offset: None,
            corner_radius: None,
            tint_alpha: None,
            rim_intensity: None,
            noise_grain: None,
        }),
    )
    .await;
    assert!(matches!(resp2, Response::Theme(t) if (t.glass.blur_radius - 26.0).abs() < 1e-3));
    assert!(ev2.is_some());

    let (resp3, _) = dispatch_compositor_request(
        &state,
        started,
        Request::SetKeymap(KeymapSpec {
            layout: "ch".into(),
            variant: "fr".into(),
            model: "pc105".into(),
            options: vec!["ctrl:nocaps".into()],
            repeat_rate: 35,
            repeat_delay_ms: 250,
        }),
    )
    .await;
    assert_eq!(resp3, Response::Ok);

    // Pause / Resume live video wallpaper over IPC
    let (resp_pause, _) = dispatch_compositor_request(
        &state,
        started,
        Request::CompositorCommand(CompositorAction::PauseWallpaper),
    )
    .await;
    assert_eq!(resp_pause, Response::Ok);
    assert!(state.read().await.wallpaper_pass.is_video_paused());

    let (resp_resume, _) = dispatch_compositor_request(
        &state,
        started,
        Request::CompositorCommand(CompositorAction::ResumeWallpaper),
    )
    .await;
    assert_eq!(resp_resume, Response::Ok);

    // Regression checks: unlocked empty workspace keeps wallpaper visible with zero opaque overlay quads
    let mut fresh = FurrytiesCompositorState::new(BackendKind::Headless, OutputInfo::default());
    let (bg_batch, bg_stats) = fresh.build_frame_batch();
    assert!(bg_stats.wallpaper_visible);
    assert_eq!(bg_batch.quad_instances.len(), 0);

    // Fullscreen window on workspace 1 occludes wallpaper; focusing window on workspace 2 resumes it
    let fs_win = fresh.map_window("mpv", "Fullscreen Video");
    fresh.apply_action(CompositorAction::ToggleFullscreen);
    assert!(fresh.wallpaper_pass.is_video_paused());
    fresh.apply_action(CompositorAction::SwitchWorkspace { id: 2 });
    let ws2_win = fresh.map_window("furryties-term", "Terminal");
    fresh.apply_action(CompositorAction::FocusWindow { window_id: fs_win });
    assert!(fresh.wallpaper_pass.is_video_paused());
    fresh.apply_action(CompositorAction::FocusWindow { window_id: ws2_win });
    assert!(!fresh.wallpaper_pass.is_video_paused());

    // Resize updates output dimensions, wallpaper UV crop, and marks redraw damage
    fresh.resize_output(1080, 1920);
    assert_eq!((fresh.output.width, fresh.output.height), (1080, 1920));
    assert!(fresh.needs_redraw());

    // Lock pauses wallpaper; unlock resumes it
    fresh.apply_action(CompositorAction::LockSession);
    assert!(fresh.wallpaper_pass.is_video_paused());
    fresh.unlock_session(std::process::id()).expect("unlock session");
    assert!(!fresh.wallpaper_pass.is_video_paused());

    // ReloadConfig refreshes theme/glass state and schedules a redraw
    let _ = fresh.damage.commit_frame(99);
    fresh.apply_action(CompositorAction::ReloadConfig);
    assert!(fresh.needs_redraw());
}

#[test]
fn drm_scanout_pixel_conversion_and_vt_guard_integration() {
    use furryties_compositor::backend::drm::{
        blit_rgba_cover_to_xrgb8888, composite_batch_onto_xrgb8888, select_present_strategy,
        DrmModesetMode, DrmPresentStrategy,
    };
    use furryties_compositor::backend::vt::{normalize_restore_mode, KD_GRAPHICS, KD_TEXT};

    assert_eq!(
        select_present_strategy(DrmModesetMode::Legacy, true, "vmwgfx"),
        DrmPresentStrategy::LegacySetCrtcAndDirtyFb
    );
    assert_eq!(normalize_restore_mode(KD_TEXT), KD_TEXT);
    assert_eq!(normalize_restore_mode(KD_GRAPHICS), KD_TEXT);

    let mut state = FurrytiesCompositorState::new(
        BackendKind::Drm,
        OutputInfo {
            name: "Virtual-1".into(),
            width: 32,
            height: 16,
            refresh_mhz: 60_000,
            scale: 1.0,
        },
    );
    let (batch, stats) = state.build_frame_batch();
    assert!(stats.wallpaper_visible);

    // Simulate a DRM dumb buffer with 64-byte padded row pitch (32 * 4 = 128 -> pitch 192)
    let pitch = 192usize;
    let mut fb = vec![0u8; pitch * 16];
    blit_rgba_cover_to_xrgb8888(
        &state.wallpaper_pass.texture.rgba,
        state.wallpaper_pass.texture.width,
        state.wallpaper_pass.texture.height,
        state.wallpaper_pass.uv_rect,
        state.wallpaper_pass.dim_factor,
        &mut fb,
        32,
        16,
        pitch,
    );
    composite_batch_onto_xrgb8888(&batch, &mut fb, 32, 16, pitch);

    // Every scanline pixel must have X channel = 0xFF and non-black wallpaper color
    assert_eq!(fb[3], 0xFF);
    assert_eq!(fb[pitch + 3], 0xFF);
    assert!(fb[0] > 0 || fb[1] > 0 || fb[2] > 0);
}

#[test]
fn evdev_keybinds_overlay_compositing_and_cursor_clamping_integration() {
    use furryties_compositor::drm_blitter::{
        clamp_cursor_pos, composite_desktop_overlay, DumbBufferSwapchain, ShmPixelBuffer,
    };
    use furryties_compositor::input::evdev::{
        decode_linux_input_event, EvdevInputEvent, EvdevKeyboardState, EV_KEY, KEY_E, KEY_ENTER,
        KEY_ESC, KEY_LEFTMETA, KEY_M, KEY_SPACE, KEY_TAB,
    };
    use furryties_compositor::wayland::layer_shell::{LayerPlane, LayerSurface};

    let mut state = FurrytiesCompositorState::new(
        BackendKind::Drm,
        OutputInfo {
            name: "Virtual-1".into(),
            width: 800,
            height: 600,
            refresh_mhz: 60_000,
            scale: 1.0,
        },
    );
    let mut kb = EvdevKeyboardState::new();

    // Super+Return spawns furryties-term and maps a tracked compositor window
    assert_eq!(
        decode_linux_input_event(EV_KEY, KEY_LEFTMETA, 1, None, None),
        Some(EvdevInputEvent::Key {
            code: KEY_LEFTMETA,
            value: 1
        })
    );
    kb.process_key(KEY_LEFTMETA, 1, &mut state.xkb_translator);
    let enter_outcome = kb
        .process_key(KEY_ENTER, 1, &mut state.xkb_translator)
        .expect("Super+Return must match");
    let spawned = state.handle_keybind_outcome(enter_outcome);
    assert_eq!(spawned.as_deref(), Some("furryties-term"));
    assert_eq!(state.windows.len(), 1);
    assert_eq!(state.windows[0].app_id, "furryties-term");

    // Super+E -> furryties-files, Super+M -> furryties-monitor
    let files_out = kb.process_key(KEY_E, 1, &mut state.xkb_translator).unwrap();
    assert_eq!(
        state.handle_keybind_outcome(files_out).as_deref(),
        Some("furryties-files")
    );
    let mon_out = kb.process_key(KEY_M, 1, &mut state.xkb_translator).unwrap();
    assert_eq!(
        state.handle_keybind_outcome(mon_out).as_deref(),
        Some("furryties-monitor")
    );

    // Super+Space toggles Launcher, Super+Tab toggles Overview, Super+Escape toggles Power Menu
    let space_out = kb.process_key(KEY_SPACE, 1, &mut state.xkb_translator).unwrap();
    state.handle_keybind_outcome(space_out);
    assert!(state.launcher_open);

    let tab_out = kb.process_key(KEY_TAB, 1, &mut state.xkb_translator).unwrap();
    state.handle_keybind_outcome(tab_out);
    assert!(state.overview_open);

    let esc_out = kb.process_key(KEY_ESC, 1, &mut state.xkb_translator).unwrap();
    state.handle_keybind_outcome(esc_out);
    assert!(state.power_menu_open);

    // Release Super and press bare Escape to dismiss all overlays
    kb.process_key(KEY_LEFTMETA, 0, &mut state.xkb_translator);
    let dismiss_out = kb.process_key(KEY_ESC, 1, &mut state.xkb_translator).unwrap();
    state.handle_keybind_outcome(dismiss_out);
    assert!(!state.launcher_open && !state.overview_open && !state.power_menu_open);

    // Attach a semi-transparent layer-shell surface and composite onto Xrgb8888Canvas
    let mut ls = LayerSurface::new(
        10,
        "furryties-topbar",
        LayerPlane::Top,
        Rect::new(0.0, 0.0, 32.0, 16.0),
    );
    ls.buffer = ShmPixelBuffer::new(32, 16, [255u8, 0, 0, 128].repeat(32 * 16));
    state.layer_surfaces.push(ls);

    // Move pointer out of bounds via absolute normalization and check clamping
    state.apply_pointer_absolute(Some(1.5), Some(-0.5));
    assert_eq!(
        clamp_cursor_pos(state.pointer.position.x, state.pointer.position.y, 800, 600),
        (799, 0)
    );

    let snap = state.build_desktop_overlay_snapshot();
    let mut swap = DumbBufferSwapchain::new(800, 600, 64);
    {
        let mut canvas = swap.back_canvas();
        canvas.clear_rgb(0, 0, 200);
        composite_desktop_overlay(&mut canvas, &snap);
        let blended = canvas.get_rgb(8, 8).unwrap();
        assert!((120..=136).contains(&blended[0]));
        assert!((92..=108).contains(&blended[2]));
    }
}

#[test]
fn dock_hitbox_dispatches_each_app_and_window_close_lifecycle() {
    use furryties_compositor::drm_blitter::{
        composite_desktop_overlay, dock_item_rect, hit_test_shell_click, window_close_button_rect,
        DumbBufferSwapchain, ShellClickAction, DOCK_ITEMS,
    };
    use furryties_compositor::input::evdev::{
        EvdevKeyboardState, BTN_LEFT, KEY_LEFTMETA, KEY_Q,
    };

    let mut state = FurrytiesCompositorState::new(
        BackendKind::Headless,
        OutputInfo {
            name: "HEADLESS-1".into(),
            width: 1280,
            height: 720,
            refresh_mhz: 60_000,
            scale: 1.0,
        },
    );

    // Verify all 7 Dock buttons map to exact, distinct ShellClickActions
    let expected = [
        ShellClickAction::ToggleLauncher,
        ShellClickAction::DockLaunchApp("furryties-term".into()),
        ShellClickAction::DockLaunchApp("furryties-files".into()),
        ShellClickAction::DockLaunchApp("furryties-monitor".into()),
        ShellClickAction::DockLaunchApp("furryties-code".into()),
        ShellClickAction::DockLaunchApp("furryties-settings".into()),
        ShellClickAction::TogglePowerMenu,
    ];
    assert_eq!(DOCK_ITEMS.len(), expected.len());

    let snap0 = state.build_desktop_overlay_snapshot();
    for (idx, exp) in expected.iter().enumerate() {
        let ir = dock_item_rect(1280, 720, idx);
        let cx = ir.x + ir.width * 0.5;
        let cy = ir.y + ir.height * 0.5;
        assert_eq!(hit_test_shell_click(cx, cy, &snap0), Some(exp.clone()));
    }

    // Helper to click a Dock item index through pointer click routing
    let click_dock = |st: &mut FurrytiesCompositorState, idx: usize| {
        let ir = dock_item_rect(1280, 720, idx);
        st.pointer.position.x = ir.x + ir.width * 0.5;
        st.pointer.position.y = ir.y + ir.height * 0.5;
        st.handle_pointer_click(BTN_LEFT, true)
    };

    // Click APPS -> toggles launcher
    assert_eq!(click_dock(&mut state, 0), None);
    assert!(state.launcher_open);
    state.dismiss_all_overlays();

    // Click TERM, FILE, MON, CODE, SET -> each spawns its own distinct built-in interactive window
    let app_slots = [
        (1usize, "furryties-term"),
        (2usize, "furryties-files"),
        (3usize, "furryties-monitor"),
        (4usize, "furryties-code"),
        (5usize, "furryties-settings"),
    ];
    for (slot, expected_id) in app_slots {
        assert_eq!(click_dock(&mut state, slot), None);
        let fid = state.focused_window.expect("focused window after dock click");
        let win = state.windows.iter().find(|w| w.id == fid).unwrap();
        assert_eq!(win.app_id, expected_id);
        assert!(win.app.is_some(), "built-in app must attach InteractiveApp");
    }
    assert_eq!(state.windows.len(), 5);

    // Clicking TERM again focuses the existing terminal instead of duplicating or opening Files
    let term_id = state
        .windows
        .iter()
        .find(|w| w.app_id == "furryties-term")
        .unwrap()
        .id;
    assert_eq!(click_dock(&mut state, 1), None);
    assert_eq!(state.windows.len(), 5);
    assert_eq!(state.focused_window, Some(term_id));
    assert_eq!(state.windows.last().unwrap().id, term_id);

    // Click PWR -> opens interactive Power Menu
    assert_eq!(click_dock(&mut state, 6), None);
    assert!(state.power_menu_open);
    state.dismiss_all_overlays();

    // Step animations to settle window geometry and render to framebuffer
    state.step_animations(1.0);
    let snap = state.build_desktop_overlay_snapshot();
    let mut swap = DumbBufferSwapchain::new(1280, 720, 64);
    {
        let mut canvas = swap.back_canvas();
        canvas.clear_rgb(16, 20, 32);
        composite_desktop_overlay(&mut canvas, &snap);
        let top_win = snap.windows.last().unwrap();
        let px = canvas
            .get_rgb(
                (top_win.rect.x + 24.0) as u32,
                (top_win.rect.y + 44.0) as u32,
            )
            .unwrap();
        assert_ne!(px, [16, 20, 32]);
    }

    // Close topmost window by clicking its red close dot
    let target_win = state.windows.last().unwrap().clone();
    let close_rect = window_close_button_rect(target_win.geometry.current());
    state.pointer.position.x = close_rect.x + close_rect.width * 0.5;
    state.pointer.position.y = close_rect.y + close_rect.height * 0.5;
    state.handle_pointer_click(BTN_LEFT, true);
    assert_eq!(state.windows.len(), 4);
    assert!(!state.windows.iter().any(|w| w.id == target_win.id));

    // Close next focused window via Super+Q keybind
    let mut kb = EvdevKeyboardState::new();
    kb.process_key_event(KEY_LEFTMETA, 1, &mut state.xkb_translator);
    let close_dispatch = kb
        .process_key_event(KEY_Q, 1, &mut state.xkb_translator)
        .expect("Super+Q must dispatch CloseFocusedWindow");
    state.handle_keyboard_dispatch(close_dispatch);
    assert_eq!(state.windows.len(), 3);

    // Cleanly close remaining windows so any PTY child threads exit cleanly
    let remaining_ids: Vec<u64> = state.windows.iter().map(|w| w.id).collect();
    for wid in remaining_ids {
        state.close_window(wid);
    }
    assert!(state.windows.is_empty());
}

#[test]
fn evdev_key_translation_and_interactive_editor_typing_and_save() {
    use furryties_compositor::apps::editor::EditorApp;
    use furryties_compositor::apps::InteractiveApp;
    use furryties_compositor::input::evdev::{
        EvdevKeyboardState, KeyboardDispatch, KEY_2, KEY_A, KEY_BACKSPACE, KEY_C, KEY_ENTER,
        KEY_LEFTCTRL, KEY_LEFTMETA, KEY_RIGHTALT, KEY_S,
    };

    let mut state = FurrytiesCompositorState::new(
        BackendKind::Headless,
        OutputInfo::default(),
    );
    let mut kb = EvdevKeyboardState::new();

    // AltGr + 2 on ch(fr) translates to '@'
    kb.process_key_event(KEY_RIGHTALT, 1, &mut state.xkb_translator);
    let at_ev = kb
        .process_key_event(KEY_2, 1, &mut state.xkb_translator)
        .expect("AltGr+2 must emit AppKey");
    assert!(matches!(at_ev, KeyboardDispatch::AppKey { ch: Some('@'), .. }));
    kb.process_key_event(KEY_RIGHTALT, 0, &mut state.xkb_translator);

    // Ctrl+C preserves letter 'c' with mods.ctrl == true
    kb.process_key_event(KEY_LEFTCTRL, 1, &mut state.xkb_translator);
    let ctrl_c = kb
        .process_key_event(KEY_C, 1, &mut state.xkb_translator)
        .expect("Ctrl+C must emit AppKey");
    assert!(matches!(
        ctrl_c,
        KeyboardDispatch::AppKey {
            mods,
            ch: Some('c'),
            ..
        } if mods.ctrl
    ));
    kb.process_key_event(KEY_LEFTCTRL, 0, &mut state.xkb_translator);

    // Auto-repeat (value == 2) while Super is held must be suppressed
    kb.process_key_event(KEY_LEFTMETA, 1, &mut state.xkb_translator);
    assert_eq!(kb.process_key_event(KEY_A, 2, &mut state.xkb_translator), None);
    kb.process_key_event(KEY_LEFTMETA, 0, &mut state.xkb_translator);

    // Interactive EditorApp typing, backspace, newline, and Ctrl+S disk persistence
    let tmp_path = std::env::temp_dir().join(format!(
        "furryties_editor_test_{}.txt",
        std::process::id()
    ));
    std::fs::write(&tmp_path, "hi\n").expect("seed temp file");

    let mut editor = EditorApp::new();
    editor.load_file(&tmp_path).expect("load temp file");
    assert_eq!(editor.lines, vec!["hi".to_string()]);
    editor.cursor_col = 2;

    let mods_none = furryties_compositor::input::keybinds::Modifiers::default();
    editor.handle_key(KEY_A, mods_none, Some('!'));
    editor.handle_key(KEY_ENTER, mods_none, None);
    editor.handle_key(KEY_A, mods_none, Some('x'));
    editor.handle_key(KEY_A, mods_none, Some('y'));
    editor.handle_key(KEY_BACKSPACE, mods_none, None);
    assert!(editor.dirty);
    assert_eq!(editor.lines, vec!["hi!".to_string(), "x".to_string()]);

    let mut mods_ctrl = mods_none;
    mods_ctrl.ctrl = true;
    let save_cmd = editor.handle_key(KEY_S, mods_ctrl, Some('s'));
    assert!(matches!(save_cmd, furryties_compositor::apps::AppCommand::Toast(_)));
    assert!(!editor.dirty);
    assert_eq!(std::fs::read_to_string(&tmp_path).unwrap(), "hi!\nx\n");
    let _ = std::fs::remove_file(&tmp_path);
}

#[test]
fn terminal_ansi_buffer_and_pty_key_encoding() {
    use furryties_compositor::apps::terminal::{encode_key_for_pty, TerminalBuffer};
    use furryties_compositor::input::evdev::{
        KEY_BACKSPACE, KEY_C, KEY_D, KEY_DOWN, KEY_ENTER, KEY_LEFT, KEY_RIGHT, KEY_TAB, KEY_UP,
    };
    use furryties_compositor::input::keybinds::Modifiers;

    let mut buf = TerminalBuffer::new(40, 8);
    buf.feed_bytes(b"\x1b]0;furryties@arch:~\x07");
    assert_eq!(buf.osc_title.as_deref(), Some("furryties@arch:~"));

    buf.feed_bytes(b"\x1b[32mhello\x1b[0m world\r\nline2");
    assert_eq!(buf.screen[0][0].ch, 'h');
    assert_eq!(buf.screen[0][0].fg, [166, 227, 161]); // SGR 32 green
    assert_eq!(buf.screen[0][6].ch, 'w');
    assert!(buf.screen_text().contains("hello world"));
    assert!(buf.screen_text().contains("line2"));

    // Clear screen resets cursor and contents
    buf.feed_bytes(b"\x1b[2J\x1b[Hfresh");
    assert_eq!(buf.cur_row, 0);
    assert_eq!(buf.cur_col, 5);
    assert!(buf.screen_text().starts_with("fresh"));

    // Scrollback accumulates overflow rows
    for i in 0..12 {
        buf.feed_bytes(format!("\r\nrow-{i}").as_bytes());
    }
    assert!(!buf.scrollback.is_empty());

    // PTY key byte encoding
    let plain = Modifiers::default();
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    assert_eq!(encode_key_for_pty(KEY_ENTER, plain, None), Some(vec![b'\r']));
    assert_eq!(encode_key_for_pty(KEY_BACKSPACE, plain, None), Some(vec![0x7f]));
    assert_eq!(encode_key_for_pty(KEY_TAB, plain, None), Some(vec![b'\t']));
    assert_eq!(encode_key_for_pty(KEY_C, ctrl, Some('c')), Some(vec![0x03]));
    assert_eq!(encode_key_for_pty(KEY_D, ctrl, Some('d')), Some(vec![0x04]));
    assert_eq!(encode_key_for_pty(KEY_UP, plain, None), Some(b"\x1b[A".to_vec()));
    assert_eq!(encode_key_for_pty(KEY_DOWN, plain, None), Some(b"\x1b[B".to_vec()));
    assert_eq!(encode_key_for_pty(KEY_RIGHT, plain, None), Some(b"\x1b[C".to_vec()));
    assert_eq!(encode_key_for_pty(KEY_LEFT, plain, None), Some(b"\x1b[D".to_vec()));
}

#[test]
fn interactive_files_launcher_settings_and_power_apps() {
    use furryties_compositor::apps::files::FilesApp;
    use furryties_compositor::apps::launcher::LauncherApp;
    use furryties_compositor::apps::power::PowerMenuApp;
    use furryties_compositor::apps::{AppCommand, InteractiveApp};
    use furryties_compositor::input::evdev::{KEY_ENTER, KEY_A};
    use furryties_compositor::input::keybinds::Modifiers;

    // FilesApp real directory listing & navigation
    let tmp_dir = std::env::temp_dir().join(format!(
        "furryties_files_test_{}",
        std::process::id()
    ));
    let sub_dir = tmp_dir.join("alpha_dir");
    let _ = std::fs::create_dir_all(&sub_dir);
    let note_file = tmp_dir.join("readme.txt");
    let wp_file = tmp_dir.join("clip.mp4");
    std::fs::write(&note_file, "hello furryties").unwrap();
    std::fs::write(&wp_file, b"mp4stub").unwrap();

    let mut files = FilesApp::new_at(tmp_dir.clone());
    assert!(files.entries.iter().any(|e| e.name == ".."));
    assert!(files.entries.iter().any(|e| e.name == "alpha_dir" && e.is_dir));
    assert!(files.entries.iter().any(|e| e.name == "readme.txt" && !e.is_dir));

    // Selecting readme.txt emits OpenFileInEditor
    let txt_idx = files.entries.iter().position(|e| e.name == "readme.txt").unwrap();
    files.selected = txt_idx;
    assert_eq!(files.activate_selected(), AppCommand::OpenFileInEditor(note_file.clone()));

    // Selecting clip.mp4 emits SetWallpaper
    let wp_idx = files.entries.iter().position(|e| e.name == "clip.mp4").unwrap();
    files.selected = wp_idx;
    assert_eq!(files.activate_selected(), AppCommand::SetWallpaper(wp_file.clone()));

    // Entering alpha_dir updates current_dir; navigate_up returns to tmp_dir
    let sub_idx = files.entries.iter().position(|e| e.name == "alpha_dir").unwrap();
    files.selected = sub_idx;
    assert_eq!(files.activate_selected(), AppCommand::None);
    assert_eq!(files.current_dir, sub_dir);
    files.navigate_up();
    assert_eq!(files.current_dir, tmp_dir);

    let _ = std::fs::remove_dir_all(&tmp_dir);

    // LauncherApp live filtering & RunInTerminal fallback
    let mut launcher = LauncherApp::new();
    let plain = Modifiers::default();
    for c in "mon".chars() {
        launcher.handle_key(KEY_A, plain, Some(c));
    }
    let items = launcher.filtered_items();
    assert_eq!(items[0].app_id.as_deref(), Some("furryties-monitor"));
    assert_eq!(
        launcher.handle_key(KEY_ENTER, plain, None),
        AppCommand::LaunchApp("furryties-monitor".into())
    );

    for c in "uname -a".chars() {
        launcher.handle_key(KEY_A, plain, Some(c));
    }
    assert_eq!(
        launcher.handle_key(KEY_ENTER, plain, None),
        AppCommand::RunInTerminal("uname -a".into())
    );

    // PowerMenuApp clickable buttons
    let mut pwr = PowerMenuApp::new();
    let pr = Rect::new(400.0, 260.0, 480.0, 180.0);
    let expected_cmds = [
        AppCommand::PowerReboot,
        AppCommand::PowerShutdown,
        AppCommand::PowerSwitchTty2,
        AppCommand::CloseSelf,
    ];
    for (idx, exp) in expected_cmds.iter().enumerate() {
        let br = PowerMenuApp::button_rect(pr, idx);
        let cmd = pwr.handle_click(br.x + br.width * 0.5, br.y + br.height * 0.5, pr);
        assert_eq!(&cmd, exp);
    }
}

#[test]
fn pty_env_preserves_wayland_display_and_launcher_exposes_firefox_and_steam() {
    use furryties_compositor::apps::launcher::LauncherApp;
    use furryties_compositor::apps::terminal::collect_pty_env_entries;
    use furryties_compositor::apps::{AppCommand, InteractiveApp};
    use furryties_compositor::input::evdev::{KEY_A, KEY_ENTER};
    use furryties_compositor::input::keybinds::{match_keybind, KeybindOutcome, Modifiers};

    let env_entries = collect_pty_env_entries();
    for required_prefix in [
        "WAYLAND_DISPLAY=",
        "DISPLAY=",
        "XDG_RUNTIME_DIR=",
        "XDG_SESSION_TYPE=wayland",
        "XDG_CURRENT_DESKTOP=",
        "XDG_SESSION_DESKTOP=",
        "MOZ_ENABLE_WAYLAND=1",
        "GDK_BACKEND=wayland,x11,*",
        "QT_QPA_PLATFORM=wayland;xcb",
        "SDL_VIDEODRIVER=wayland",
        "ELECTRON_OZONE_PLATFORM_HINT=auto",
    ] {
        assert!(
            env_entries.iter().any(|e| e.starts_with(required_prefix)),
            "PTY environment must contain entry starting with '{required_prefix}'"
        );
    }

    // Super+B -> firefox, Super+G -> steam
    let sup = Modifiers {
        super_key: true,
        ..Default::default()
    };
    assert_eq!(
        match_keybind(sup, "b"),
        Some(KeybindOutcome::Spawn("firefox".into()))
    );
    assert_eq!(
        match_keybind(sup, "g"),
        Some(KeybindOutcome::Spawn("steam".into()))
    );

    // Launcher filters Firefox and Steam
    let mut launcher = LauncherApp::new();
    let plain = Modifiers::default();
    for c in "fire".chars() {
        launcher.handle_key(KEY_A, plain, Some(c));
    }
    assert_eq!(
        launcher.filtered_items()[0].app_id.as_deref(),
        Some("firefox")
    );
    assert_eq!(
        launcher.handle_key(KEY_ENTER, plain, None),
        AppCommand::LaunchApp("firefox".into())
    );

    for c in "steam".chars() {
        launcher.handle_key(KEY_A, plain, Some(c));
    }
    assert_eq!(
        launcher.filtered_items()[0].app_id.as_deref(),
        Some("steam")
    );
    assert_eq!(
        launcher.handle_key(KEY_ENTER, plain, None),
        AppCommand::LaunchApp("steam".into())
    );
}


