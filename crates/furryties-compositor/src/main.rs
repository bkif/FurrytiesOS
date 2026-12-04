//! `furryties-compositor` — FurrytiesOS Wayland compositor with Liquid Glass rendering,
//! DRM/KMS scanout (`KD_GRAPHICS` VT takeover + `vmwgfx` `drmModeDirtyFB` flushing),
//! non-blocking `/dev/input/event*` `ch-fr` keybind & pointer handling, and real-time
//! looping video live wallpaper presentation.

use anyhow::Result;
use clap::Parser;
use furryties_compositor::apps::is_builtin_interactive_app;
use furryties_compositor::backend::drm::{
    blit_rgba_cover_to_xrgb8888, composite_batch_onto_xrgb8888, DrmBackend, DrmModesetMode,
    DrmScanoutSession,
};
use furryties_compositor::backend::headless::HeadlessBackend;
use furryties_compositor::backend::winit::WinitBackend;
use furryties_compositor::backend::BackendKind;
use furryties_compositor::drm_blitter::{
    composite_desktop_overlay, DesktopOverlaySnapshot, DirtyRectCoalescer, DumbBufferSwapchain,
    Xrgb8888Canvas,
};
use furryties_compositor::input::evdev::{EvdevInputEvent, EvdevKeyboardState, EvdevPoller};
use furryties_compositor::ipc_bridge;
use furryties_compositor::render::wallpaper_pass::WallpaperRenderPass;
use furryties_compositor::state::FurrytiesCompositorState;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::Rect;
use furryties_ui::renderer::batch::GpuDrawBatch;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{info, warn};

#[derive(Debug, Parser)]
#[command(name = "furryties-compositor", version, about = "FurrytiesOS Wayland Compositor")]
struct Args {
    /// Force nested Winit backend instead of DRM/KMS.
    #[arg(long)]
    winit: bool,

    /// Run headless virtual framebuffer backend (CI / remote virtual display).
    #[arg(long)]
    headless: bool,

    /// Initial output width in logical pixels (Winit/Headless mode).
    #[arg(long, default_value_t = 1920)]
    width: u32,

    /// Initial output height in logical pixels (Winit/Headless mode).
    #[arg(long, default_value_t = 1080)]
    height: u32,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furryties_compositor=info".into()),
        )
        .init();

    let args = Args::parse();
    let (kind, output, drm_session, software_mode) = if args.headless {
        let h = HeadlessBackend::new("HEADLESS-1", args.width, args.height, 60_000);
        (BackendKind::Headless, h.output, None, true)
    } else if args.winit
        || std::env::var("DISPLAY").is_ok()
        || std::env::var("WAYLAND_DISPLAY").is_ok()
    {
        let w = WinitBackend::new(args.width, args.height);
        (BackendKind::Winit, w.output, None, false)
    } else {
        let d = DrmBackend::probe();
        let fallback_out = d.outputs.first().cloned().unwrap_or_default();
        info!(
            device = %d.primary_node.display(),
            driver = %d.driver_name,
            modeset = ?d.modeset_mode,
            software_renderer = d.software_renderer,
            "DRM backend probe completed"
        );
        if d.modeset_mode == DrmModesetMode::SoftwareFallback {
            let h = HeadlessBackend::new(&fallback_out.name, args.width, args.height, 60_000);
            (BackendKind::Headless, h.output, None, true)
        } else {
            match DrmScanoutSession::open(&d) {
                Ok(session) => {
                    let real_out = session.output_info();
                    (BackendKind::Drm, real_out, Some(session), d.software_renderer)
                }
                Err(err) => {
                    warn!(
                        device = %d.primary_node.display(),
                        driver = %d.driver_name,
                        error = %err,
                        "DRM/KMS scanout activation failed; continuing without direct KMS presentation"
                    );
                    (BackendKind::Drm, fallback_out, None, d.software_renderer)
                }
            }
        }
    };

    let init_w = output.width.max(1);
    let init_h = output.height.max(1);
    info!(?kind, output = %output.name, width = output.width, height = output.height, "starting furryties-compositor");
    let state = Arc::new(RwLock::new(FurrytiesCompositorState::new(kind, output)));
    {
        let mut st = state.write().await;
        st.xwayland.mark_ready();
        let rules_path = furryties_compositor::window_rules::WindowRuleEngine::default_config_path();
        st.window_rules =
            furryties_compositor::window_rules::WindowRuleEngine::load_or_default(&rules_path);
        info!(
            rules = st.window_rules.rules.len(),
            primary_output = ?st.hotplug.primary_output().map(|o| o.name.as_str()),
            "loaded compositor window rules and hotplug layout"
        );
    }

    sync_activation_environment();

    let mut evdev_poller = EvdevPoller::open_all();
    info!(
        evdev_devices = evdev_poller.device_count(),
        keymap = "ch(fr)",
        "initialized non-blocking /dev/input/event* poller"
    );

    let drm_session = Arc::new(Mutex::new(drm_session));
    let software_fb = Arc::new(Mutex::new((
        DumbBufferSwapchain::new(init_w, init_h, 64),
        DirtyRectCoalescer::new(init_w, init_h, 32),
    )));

    // Present Frame 0 immediately (poster frame + Liquid Glass TopBar/Dock/cursor) so
    // graphical scanout replaces tty1 console output without waiting for decoded video.
    {
        let mut st = state.write().await;
        let mut cpu_prev = None;
        let (cpu_pct, mem_pct) = sample_linux_cpu_mem(&mut cpu_prev);
        st.cpu_usage_pct = cpu_pct;
        st.mem_usage_pct = mem_pct;
        st.damage.mark_full_damage();
        let (batch, _stats) = st.build_frame_batch();
        let overlay = st.build_desktop_overlay_snapshot();
        let damage_rects = st.damage.commit_frame(0);
        present_compositor_frame(
            &drm_session,
            &software_fb,
            &st.wallpaper_pass,
            &batch,
            &st.theme,
            &damage_rects,
            Some(&overlay),
        );
    }

    // Continuous frame, live video wallpaper, and non-blocking evdev input scheduler:
    // - Polls `/dev/input/event*` at 125 Hz (8 ms) without ever blocking frame presentation
    // - Wakes immediately on every decoded RGBA video frame (`video_redraw.notified()`)
    // - Ticks at 24 Hz (41 ms) in VM/software mode or 60 Hz (16 ms) on hardware GPUs
    let anim_state = Arc::clone(&state);
    let anim_drm = Arc::clone(&drm_session);
    let anim_sw = Arc::clone(&software_fb);
    let video_redraw = state
        .read()
        .await
        .wallpaper_pass
        .video_engine
        .redraw_notifier();
    let tick_ms = if software_mode { 41 } else { 16 };
    let tick_dt = tick_ms as f32 / 1000.0;

    let render_task = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(tick_ms));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut input_tick = tokio::time::interval(Duration::from_millis(8));
        input_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut kb_state = EvdevKeyboardState::new();
        let mut cpu_prev: Option<(u64, u64)> = None;
        let mut last_telemetry = Instant::now();

        loop {
            tokio::select! {
                _ = input_tick.tick() => {
                    let events = evdev_poller.poll_events();
                    let mut st = anim_state.write().await;
                    let mut needs_present = false;
                    if !events.is_empty() {
                        let bounds = Rect::new(
                            0.0,
                            0.0,
                            st.output.width as f32,
                            st.output.height as f32,
                        );
                        for ev in events {
                            match ev {
                                EvdevInputEvent::Key { code, value } => {
                                    if let Some(dispatch) = kb_state.process_key_event(
                                        code,
                                        value,
                                        &mut st.xkb_translator,
                                    ) {
                                        if let Some(bin) = st.handle_keyboard_dispatch(dispatch) {
                                            if !is_builtin_interactive_app(&bin) {
                                                spawn_compositor_app(&bin);
                                            }
                                        }
                                        needs_present = true;
                                    }
                                }
                                EvdevInputEvent::RelMotion { dx, dy } => {
                                    st.pointer.apply_relative_motion(dx, dy, 0.008, bounds);
                                    st.damage.mark_full_damage();
                                    needs_present = true;
                                }
                                EvdevInputEvent::AbsMotion { norm_x, norm_y } => {
                                    st.apply_pointer_absolute(norm_x, norm_y);
                                    needs_present = true;
                                }
                                EvdevInputEvent::Button { code, pressed } => {
                                    if let Some(bin) = st.handle_pointer_click(code, pressed) {
                                        if !is_builtin_interactive_app(&bin) {
                                            spawn_compositor_app(&bin);
                                        }
                                    }
                                    st.damage.mark_full_damage();
                                    needs_present = true;
                                }
                                EvdevInputEvent::Scroll { .. } => {}
                            }
                        }
                    }

                    if st.tick_interactive_apps() {
                        needs_present = true;
                    }

                    if needs_present {
                        let (batch, _stats) = st.build_frame_batch();
                        let overlay = st.build_desktop_overlay_snapshot();
                        let damage_rects = st.damage.commit_frame(1);
                        present_compositor_frame(
                            &anim_drm,
                            &anim_sw,
                            &st.wallpaper_pass,
                            &batch,
                            &st.theme,
                            &damage_rects,
                            Some(&overlay),
                        );
                    }
                }
                _ = tick.tick() => {
                    let mut st = anim_state.write().await;
                    let mut needs_present = st.step_animations(tick_dt);
                    if last_telemetry.elapsed() >= Duration::from_secs(1) {
                        let (cpu_pct, mem_pct) = sample_linux_cpu_mem(&mut cpu_prev);
                        st.cpu_usage_pct = cpu_pct;
                        st.mem_usage_pct = mem_pct;
                        last_telemetry = Instant::now();
                        st.damage.mark_full_damage();
                        needs_present = true;
                    }
                    if needs_present {
                        let (batch, _stats) = st.build_frame_batch();
                        let overlay = st.build_desktop_overlay_snapshot();
                        let damage_rects = st.damage.commit_frame(1);
                        present_compositor_frame(
                            &anim_drm,
                            &anim_sw,
                            &st.wallpaper_pass,
                            &batch,
                            &st.theme,
                            &damage_rects,
                            Some(&overlay),
                        );
                    }
                }
                _ = video_redraw.notified() => {
                    let mut st = anim_state.write().await;
                    if st.wallpaper_pass.poll_video_frame() {
                        st.damage.mark_full_damage();
                        let (batch, _stats) = st.build_frame_batch();
                        let overlay = st.build_desktop_overlay_snapshot();
                        let damage_rects = st.damage.commit_frame(1);
                        present_compositor_frame(
                            &anim_drm,
                            &anim_sw,
                            &st.wallpaper_pass,
                            &batch,
                            &st.theme,
                            &damage_rects,
                            Some(&overlay),
                        );
                    }
                }
            }
        }
    });

    // Run IPC server until SIGINT or SIGTERM so `DrmScanoutSession` and `VtGuard` always
    // drop cleanly and restore `KD_TEXT` + saved CRTC on compositor exit.
    let ipc_res = run_until_shutdown(state).await;

    render_task.abort();
    let _ = render_task.await;

    // Deterministically tear down DRM scanout and restore VT to KD_TEXT before exiting.
    if let Ok(mut guard) = drm_session.lock() {
        guard.take();
    }

    ipc_res
}

/// Resolves canonical Wayland / XWayland / toolkit / D-Bus environment pairs
/// without panicking if parent variables are absent.
fn resolved_gui_env() -> Vec<(&'static str, String)> {
    let wayland_display =
        std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".to_string());
    let x11_display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".to_string());
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| {
        #[cfg(target_os = "linux")]
        {
            format!("/run/user/{}", unsafe { libc::geteuid() })
        }
        #[cfg(not(target_os = "linux"))]
        {
            "/run/user/1000".to_string()
        }
    });
    let current_desktop =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Furryties".to_string());
    let session_desktop =
        std::env::var("XDG_SESSION_DESKTOP").unwrap_or_else(|_| "furryties".to_string());
    let path_val = std::env::var("PATH")
        .unwrap_or_else(|_| "/usr/local/sbin:/usr/local/bin:/usr/bin:/bin".to_string());

    let mut pairs = vec![
        ("WAYLAND_DISPLAY", wayland_display),
        ("DISPLAY", x11_display),
        ("XDG_RUNTIME_DIR", runtime_dir.clone()),
        ("XDG_SESSION_TYPE", "wayland".to_string()),
        ("XDG_CURRENT_DESKTOP", current_desktop),
        ("XDG_SESSION_DESKTOP", session_desktop),
        ("MOZ_ENABLE_WAYLAND", "1".to_string()),
        ("GDK_BACKEND", "wayland,x11,*".to_string()),
        ("QT_QPA_PLATFORM", "wayland;xcb".to_string()),
        ("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1".to_string()),
        ("SDL_VIDEODRIVER", "wayland".to_string()),
        ("CLUTTER_BACKEND", "wayland".to_string()),
        ("ELECTRON_OZONE_PLATFORM_HINT", "auto".to_string()),
        ("PATH", path_val),
    ];

    if let Ok(bus) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        if !bus.is_empty() {
            pairs.push(("DBUS_SESSION_BUS_ADDRESS", bus));
        }
    } else {
        let candidate_bus = format!("{runtime_dir}/bus");
        if std::path::Path::new(&candidate_bus).exists() {
            pairs.push(("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={candidate_bus}")));
        }
    }

    for vm_key in [
        "LIBGL_ALWAYS_SOFTWARE",
        "WLR_NO_HARDWARE_CURSORS",
        "WLR_RENDERER_ALLOW_SOFTWARE",
        "GALLIUM_DRIVER",
    ] {
        if let Ok(val) = std::env::var(vm_key) {
            if !val.is_empty() {
                pairs.push((vm_key, val));
            }
        }
    }

    pairs
}

/// Synchronizes graphical session environment variables with D-Bus and `systemd --user`
/// asynchronously so portals, Firefox, and Steam always see `WAYLAND_DISPLAY` and `DISPLAY`.
fn sync_activation_environment() {
    let env_pairs = resolved_gui_env();
    let var_names: Vec<&'static str> = env_pairs.iter().map(|(k, _)| *k).collect();

    let mut dbus_cmd = tokio::process::Command::new("dbus-update-activation-environment");
    dbus_cmd
        .arg("--systemd")
        .args(&var_names)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in &env_pairs {
        dbus_cmd.env(k, v);
    }
    let _ = dbus_cmd.spawn();

    let mut sysd_cmd = tokio::process::Command::new("systemctl");
    sysd_cmd
        .args(["--user", "import-environment"])
        .args(&var_names)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in &env_pairs {
        sysd_cmd.env(k, v);
    }
    let _ = sysd_cmd.spawn();
}

/// Spawns a desktop application detached from the compositor event loop with
/// complete Wayland, XWayland, D-Bus, and toolkit environment variables populated.
fn spawn_compositor_app(binary: &str) {
    let env_pairs = resolved_gui_env();
    let wayland_display = env_pairs
        .iter()
        .find(|(k, _)| *k == "WAYLAND_DISPLAY")
        .map(|(_, v)| v.as_str())
        .unwrap_or("wayland-0");
    let x11_display = env_pairs
        .iter()
        .find(|(k, _)| *k == "DISPLAY")
        .map(|(_, v)| v.as_str())
        .unwrap_or(":0");

    let mut cmd = tokio::process::Command::new(binary);
    for (k, v) in &env_pairs {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    match cmd.spawn() {
        Ok(child) => {
            info!(
                binary,
                pid = child.id(),
                wayland_display = %wayland_display,
                display = %x11_display,
                "spawned application from compositor shortcut"
            );
        }
        Err(err) => {
            warn!(binary, error = %err, "failed to spawn compositor application");
        }
    }
}

/// Lightweight non-blocking `/proc/stat` and `/proc/meminfo` sampler for TopBar telemetry.
fn sample_linux_cpu_mem(prev_cpu: &mut Option<(u64, u64)>) -> (f32, f32) {
    let mut cpu_pct = 0.0f32;
    if let Ok(stat) = std::fs::read_to_string("/proc/stat") {
        if let Some(first) = stat.lines().next() {
            let nums: Vec<u64> = first
                .split_whitespace()
                .skip(1)
                .filter_map(|t| t.parse::<u64>().ok())
                .collect();
            if nums.len() >= 4 {
                let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
                let total: u64 = nums.iter().copied().sum();
                if let Some((prev_total, prev_idle)) = *prev_cpu {
                    let dt = total.saturating_sub(prev_total);
                    let di = idle.saturating_sub(prev_idle);
                    if dt > 0 {
                        cpu_pct = ((dt.saturating_sub(di)) as f32 / dt as f32 * 100.0)
                            .clamp(0.0, 100.0);
                    }
                }
                *prev_cpu = Some((total, idle));
            }
        }
    }

    let mut mem_total = 0u64;
    let mut mem_avail = 0u64;
    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                mem_total = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                mem_avail = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
            }
        }
    }
    let mem_pct = if mem_total > 0 {
        (mem_total.saturating_sub(mem_avail) as f32 / mem_total as f32 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    (cpu_pct, mem_pct)
}

async fn run_until_shutdown(state: Arc<RwLock<FurrytiesCompositorState>>) -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate())?;
        tokio::select! {
            res = ipc_bridge::run_compositor_ipc(state) => res,
            _ = tokio::signal::ctrl_c() => {
                info!("received SIGINT; shutting down furryties-compositor cleanly");
                Ok(())
            }
            _ = sigterm.recv() => {
                info!("received SIGTERM; shutting down furryties-compositor cleanly");
                Ok(())
            }
        }
    }

    #[cfg(not(unix))]
    {
        tokio::select! {
            res = ipc_bridge::run_compositor_ipc(state) => res,
            _ = tokio::signal::ctrl_c() => {
                info!("received Ctrl-C; shutting down furryties-compositor cleanly");
                Ok(())
            }
        }
    }
}

/// Presents a rendered compositor frame either directly to the active DRM/KMS scanout session
/// (with coalesced `drmModeDirtyFB` damage clips) or to the pitch-aligned software
/// [`DumbBufferSwapchain`] when running in headless/nested fallback mode.
fn present_compositor_frame(
    drm_session: &Arc<Mutex<Option<DrmScanoutSession>>>,
    software_fb: &Arc<Mutex<(DumbBufferSwapchain, DirtyRectCoalescer)>>,
    wallpaper: &WallpaperRenderPass,
    batch: &GpuDrawBatch,
    theme: &ThemeTokens,
    damage_rects: &[Rect],
    overlay: Option<&DesktopOverlaySnapshot>,
) {
    if let Ok(mut guard) = drm_session.lock() {
        if let Some(sess) = guard.as_mut() {
            sess.present_frame_with_overlay(wallpaper, batch, theme, damage_rects, overlay);
            return;
        }
    }

    if let Ok(mut sw_guard) = software_fb.lock() {
        let (swapchain, coalescer) = &mut *sw_guard;
        coalescer.clear();
        if damage_rects.is_empty() {
            coalescer.mark_full();
        } else {
            for &rect in damage_rects {
                coalescer.push(rect);
            }
            if coalescer.clips().is_empty() {
                coalescer.mark_full();
            }
        }
        let _clips = coalescer.take_clips();
        {
            let canvas = swapchain.back_canvas();
            let w = canvas.width;
            let h = canvas.height;
            let pitch = canvas.pitch_bytes;
            let pixels: &mut [u8] = canvas.data;
            blit_rgba_cover_to_xrgb8888(
                &wallpaper.texture.rgba,
                wallpaper.texture.width,
                wallpaper.texture.height,
                wallpaper.uv_rect,
                wallpaper.dim_factor,
                pixels,
                w,
                h,
                pitch,
            );
            composite_batch_onto_xrgb8888(batch, pixels, w, h, pitch);
            if let Some(ov) = overlay {
                if let Ok(mut ov_canvas) = Xrgb8888Canvas::new(w, h, pitch, pixels) {
                    composite_desktop_overlay(&mut ov_canvas, ov);
                }
            }
        }
        let _frame = swapchain.swap();
    }
}
