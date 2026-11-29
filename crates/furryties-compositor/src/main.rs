//! `furryties-compositor` — FurrytiesOS Wayland compositor with Liquid Glass rendering.

use anyhow::Result;
use clap::Parser;
use furryties_compositor::backend::drm::DrmBackend;
use furryties_compositor::backend::headless::HeadlessBackend;
use furryties_compositor::backend::winit::WinitBackend;
use furryties_compositor::backend::BackendKind;
use furryties_compositor::ipc_bridge;
use furryties_compositor::state::FurrytiesCompositorState;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::info;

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
    let (kind, output) = if args.headless {
        let h = HeadlessBackend::new("HEADLESS-1", args.width, args.height, 60_000);
        (BackendKind::Headless, h.output)
    } else if args.winit
        || std::env::var("DISPLAY").is_ok()
        || std::env::var("WAYLAND_DISPLAY").is_ok()
    {
        let w = WinitBackend::new(args.width, args.height);
        (BackendKind::Winit, w.output)
    } else {
        let d = DrmBackend::probe();
        let out = d.outputs.first().cloned().unwrap_or_default();
        info!(
            device = %d.primary_node.display(),
            driver = %d.driver_name,
            modeset = ?d.modeset_mode,
            software_renderer = d.software_renderer,
            "DRM backend probe completed"
        );
        if d.modeset_mode == furryties_compositor::backend::drm::DrmModesetMode::SoftwareFallback {
            let h = HeadlessBackend::new(&out.name, args.width, args.height, 60_000);
            (BackendKind::Headless, h.output)
        } else {
            (BackendKind::Drm, out)
        }
    };

    info!(?kind, output = %output.name, "starting furryties-compositor");
    let state = Arc::new(RwLock::new(FurrytiesCompositorState::new(kind, output)));
    state.write().await.xwayland.mark_ready();

    // 60 Hz animation & live video frame scheduler (wakes immediately on new decoded RGBA frames)
    let anim_state = Arc::clone(&state);
    let video_redraw = state
        .read()
        .await
        .wallpaper_pass
        .video_engine
        .redraw_notifier();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(16));
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let mut st = anim_state.write().await;
                    if st.step_animations(1.0 / 60.0) {
                        let _ = st.build_frame_batch();
                        let _ = st.damage.commit_frame(1);
                    }
                }
                _ = video_redraw.notified() => {
                    let mut st = anim_state.write().await;
                    if st.wallpaper_pass.poll_video_frame() {
                        st.damage.mark_full_damage();
                        let _ = st.build_frame_batch();
                        let _ = st.damage.commit_frame(1);
                    }
                }
            }
        }
    });

    ipc_bridge::run_compositor_ipc(state).await
}
