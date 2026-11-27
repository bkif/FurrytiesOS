//! `onyx-shell` — Onyx OS Liquid Glass desktop shell (`wlr-layer-shell` host).

mod control_center;
mod dock;
mod launcher;
mod lockscreen;
mod notifications;
mod topbar;
mod wallpaper;

use crate::control_center::ControlCenter;
use crate::dock::Dock;
use crate::launcher::Launcher;
use crate::lockscreen::LockScreen;
use crate::notifications::NotificationCenter;
use crate::topbar::TopBar;
use crate::wallpaper::WallpaperSurface;
use anyhow::Result;
use onyx_ipc::client::{ClientConfig, IpcClient};
use onyx_ipc::protocol::{Event, Request, Response};
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::types::SystemStatus;
use onyx_ui::layout::compute_layout;
use onyx_ui::math::Rect;
use onyx_ui::renderer::pipeline::RenderBatch;
use std::time::Duration;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_shell=info".into()),
        )
        .init();

    let sock = resolve_daemon_socket_path();
    info!(path = %sock.display(), "starting onyx-shell");

    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();

    let mut status = SystemStatus::default();
    if let Ok(Response::Status(s)) = client.request(Request::GetStatus).await {
        status = *s;
    }

    let mut wallpaper = WallpaperSurface::new();
    let mut topbar = TopBar::new();
    let mut dock = Dock::new();
    let control_center = ControlCenter::new();
    let _launcher = Launcher::new();
    let mut notifications = NotificationCenter::new();
    let _lockscreen = LockScreen::new();
    let mut batch = RenderBatch::new();

    let mut frame_tick = tokio::time::interval(Duration::from_millis(16));

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("onyx-shell shutting down");
                break;
            }
            Ok(ev) = events.recv() => {
                match ev {
                    Event::MetricsTick(m) => {
                        status.metrics = m;
                        topbar.push_metrics(&status);
                    }
                    Event::ThemeUpdated(t) => status.theme = *t,
                    Event::WorkspacesChanged(ws) => status.workspaces = ws,
                    Event::NotificationAdded(n) => notifications.push(n),
                    Event::ProfileChanged(p) => status.profile = p,
                    Event::AudioChanged(a) => status.audio = a,
                    Event::NetworkChanged(n) => status.network = n,
                    Event::BluetoothChanged(b) => status.bluetooth = b,
                    Event::BrightnessChanged(b) => status.brightness = b,
                    Event::WallpaperChanged(p) => wallpaper.transition_to(p),
                }
            }
            _ = frame_tick.tick() => {
                wallpaper.step(1.0 / 60.0);
                dock.step(1.0 / 60.0);
                batch.clear();
                let bar_tree = topbar.build_tree(&status, &status.theme);
                let bar_layout = compute_layout(&bar_tree.to_layout_node(), Rect::new(12.0, 8.0, 1896.0, 36.0));
                batch.emit_tree(&bar_tree, &bar_layout, &status.theme);
                if control_center.visible {
                    let cc_tree = control_center.build_tree(&status, &status.theme);
                    let cc_layout = compute_layout(&cc_tree.to_layout_node(), Rect::new(1528.0, 52.0, 380.0, 420.0));
                    batch.emit_tree(&cc_tree, &cc_layout, &status.theme);
                }
            }
        }
    }

    Ok(())
}
