//! `onyx-monitor` — Onyx OS real-time hardware & process monitor.

mod history;
mod processes;
mod ui;

use crate::history::TelemetryHistory;
use anyhow::Result;
use onyx_ipc::client::{ClientConfig, IpcClient};
use onyx_ipc::protocol::Event;
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::compute_layout;
use onyx_ui::math::Rect;
use onyx_ui::renderer::pipeline::RenderBatch;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_monitor=info".into()),
        )
        .init();

    let sock = resolve_daemon_socket_path();
    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();
    let mut hist = TelemetryHistory::new();
    let mut theme = ThemeTokens::default();
    let procs = processes::scan_processes();

    info!(processes = procs.len(), "onyx-monitor initialized");
    let tree = ui::build_monitor_ui(&hist, &procs, &theme);
    let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, 1024.0, 680.0));
    let mut batch = RenderBatch::new();
    batch.emit_tree(&tree, &layout, &theme);

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            info!("onyx-monitor shutting down");
        }
        Ok(ev) = events.recv() => {
            match ev {
                Event::MetricsTick(m) => hist.record(&m),
                Event::ThemeUpdated(t) => theme = *t,
                _ => {}
            }
        }
    }

    Ok(())
}
