//! `onyx-compositor` — Onyx OS Wayland compositor with Liquid Glass rendering.

use anyhow::Result;
use clap::Parser;
use onyx_compositor::backend::drm::DrmBackend;
use onyx_compositor::backend::headless::HeadlessBackend;
use onyx_compositor::backend::winit::WinitBackend;
use onyx_compositor::backend::BackendKind;
use onyx_compositor::ipc_bridge;
use onyx_compositor::state::OnyxCompositorState;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::info;

#[derive(Debug, Parser)]
#[command(name = "onyx-compositor", version, about = "Onyx OS Wayland Compositor")]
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
                .unwrap_or_else(|_| "onyx_compositor=info".into()),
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
        (BackendKind::Drm, out)
    };

    info!(?kind, output = %output.name, "starting onyx-compositor");
    let state = Arc::new(RwLock::new(OnyxCompositorState::new(kind, output)));
    state.write().await.xwayland.mark_ready();

    // 60 Hz animation ticker for spring-interpolated window geometry & transitions
    let anim_state = Arc::clone(&state);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(16));
        loop {
            tick.tick().await;
            anim_state.write().await.step_animations(1.0 / 60.0);
        }
    });

    ipc_bridge::run_compositor_ipc(state).await
}
