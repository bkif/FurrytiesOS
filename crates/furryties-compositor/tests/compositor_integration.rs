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
