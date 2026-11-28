//! `onyx-term` — Onyx OS GPU-accelerated terminal emulator binary.

use anyhow::Result;
use onyx_ipc::client::{ClientConfig, IpcClient};
use onyx_ipc::protocol::Event;
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::types::ThemeTokens;
use onyx_term::config::TerminalConfig;
use onyx_term::gpu_render::TermGpuRenderer;
use onyx_term::pty::{PtySession, PtySpawnSpec};
use onyx_term::tabs::TabManager;
use onyx_ui::math::Rect;
use tracing::{info, warn};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_term=info".into()),
        )
        .init();

    let cfg_path = TerminalConfig::default_config_path();
    let config = TerminalConfig::load_or_default(&cfg_path);
    let shell = config.resolved_shell();

    let sock = resolve_daemon_socket_path();
    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();

    let theme = ThemeTokens::default();
    let mut tabs = TabManager::new(config.clone(), theme.clone(), 120, 36);
    let mut renderer = TermGpuRenderer::new(theme);

    let viewport = Rect::new(0.0, 0.0, 1280.0, 720.0);
    tabs.resize_active_tab_panes(viewport, 2.0);
    info!(%shell, tabs = tabs.tabs.len(), "starting onyx-term");

    let spec = PtySpawnSpec::new(&shell, 120, 36);
    match PtySession::spawn_with_spec(&spec) {
        Ok((_session, _reader)) => {
            if let Some(pane) = tabs.active_pane_mut() {
                pane.feed_bytes(b"Onyx OS Terminal ready.\r\n", true);
            }
        }
        Err(err) => {
            warn!(error = %err, "PTY spawn unavailable; running in offline buffer mode");
            if let Some(pane) = tabs.active_pane_mut() {
                pane.feed_bytes(b"Onyx OS Terminal (offline fallback mode).\r\n", true);
            }
        }
    }

    if let Some(pane) = tabs.active_pane() {
        let _frame = renderer.build_frame(&pane.processor.grid, viewport, &config, 1.0 / 60.0, true);
    }

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("onyx-term shutting down");
                break;
            }
            Ok(ev) = events.recv() => {
                if let Event::ThemeUpdated(tokens) = ev {
                    renderer.sync_theme(*tokens.clone());
                    tabs.sync_theme(*tokens);
                }
            }
        }
    }

    Ok(())
}
