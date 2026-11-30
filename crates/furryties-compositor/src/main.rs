//! `furryties-compositor` — FurrytiesOS Wayland compositor with Liquid Glass rendering,
//! DRM/KMS scanout (`KD_GRAPHICS` VT takeover + `vmwgfx` `drmModeDirtyFB` flushing), and
//! real-time looping video live wallpaper presentation.

use anyhow::Result;
use clap::Parser;
use furryties_compositor::backend::drm::{
    blit_rgba_cover_to_xrgb8888, composite_batch_onto_xrgb8888, DrmBackend, DrmModesetMode,
    DrmScanoutSession,
};
use furryties_compositor::backend::headless::HeadlessBackend;
use furryties_compositor::backend::winit::WinitBackend;
use furryties_compositor::backend::BackendKind;
use furryties_compositor::drm_blitter::{DirtyRectCoalescer, DumbBufferSwapchain};
use furryties_compositor::ipc_bridge;
use furryties_compositor::render::wallpaper_pass::WallpaperRenderPass;
use furryties_compositor::state::FurrytiesCompositorState;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::Rect;
use furryties_ui::renderer::batch::GpuDrawBatch;
use std::sync::{Arc, Mutex};
use std::time::Duration;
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

    let drm_session = Arc::new(Mutex::new(drm_session));
    let software_fb = Arc::new(Mutex::new((
        DumbBufferSwapchain::new(init_w, init_h, 64),
        DirtyRectCoalescer::new(init_w, init_h, 32),
    )));

    // Present Frame 0 immediately (poster frame / procedural backdrop) so graphical scanout
    // replaces tty1 console output without waiting for the first decoded video frame.
    {
        let mut st = state.write().await;
        st.damage.mark_full_damage();
        let (batch, _stats) = st.build_frame_batch();
        let damage_rects = st.damage.commit_frame(0);
        present_compositor_frame(
            &drm_session,
            &software_fb,
            &st.wallpaper_pass,
            &batch,
            &st.theme,
            &damage_rects,
        );
    }

    // Continuous frame & live video wallpaper scheduler:
    // - Wakes immediately on every decoded RGBA video frame (`video_redraw.notified()`)
    // - Ticks at 24 Hz (41 ms) in VM/software mode or 60 Hz (16 ms) on hardware GPUs so
    //   animations and looping video wallpaper present continuously even with zero input.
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
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let mut st = anim_state.write().await;
                    let needs_present = st.step_animations(tick_dt);
                    if needs_present {
                        let (batch, _stats) = st.build_frame_batch();
                        let damage_rects = st.damage.commit_frame(1);
                        present_compositor_frame(
                            &anim_drm,
                            &anim_sw,
                            &st.wallpaper_pass,
                            &batch,
                            &st.theme,
                            &damage_rects,
                        );
                    }
                }
                _ = video_redraw.notified() => {
                    let mut st = anim_state.write().await;
                    if st.wallpaper_pass.poll_video_frame() {
                        st.damage.mark_full_damage();
                        let (batch, _stats) = st.build_frame_batch();
                        let damage_rects = st.damage.commit_frame(1);
                        present_compositor_frame(
                            &anim_drm,
                            &anim_sw,
                            &st.wallpaper_pass,
                            &batch,
                            &st.theme,
                            &damage_rects,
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
) {
    if let Ok(mut guard) = drm_session.lock() {
        if let Some(sess) = guard.as_mut() {
            sess.present_frame_with_damage(wallpaper, batch, theme, damage_rects);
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
        }
        let _frame = swapchain.swap();
    }
}
