//! `onyx-term` — Onyx OS GPU-accelerated terminal emulator.

mod ansi;
mod gpu_render;
mod grid;
mod pty;
mod splits;

use crate::ansi::AnsiProcessor;
use crate::gpu_render::TermGpuRenderer;
use crate::splits::SplitNode;
use anyhow::Result;
use onyx_ipc::client::{ClientConfig, IpcClient};
use onyx_ipc::protocol::Event;
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::math::Rect;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_term=info".into()),
        )
        .init();

    let sock = resolve_daemon_socket_path();
    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();

    let mut processor = AnsiProcessor::new(120, 36);
    let mut renderer = TermGpuRenderer::new(ThemeTokens::default());
    let root_split = SplitNode::Leaf { pane_id: 1 };
    let mut pane_rects = Vec::new();
    root_split.layout(Rect::new(0.0, 0.0, 1280.0, 720.0), &mut pane_rects);

    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    info!(%shell, panes = pane_rects.len(), "starting onyx-term");

    if let Ok((_session, _reader)) = pty::PtySession::spawn(&shell, 120, 36) {
        processor.advance(b"Onyx OS Terminal ready.\r\n");
    }

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            info!("onyx-term shutting down");
        }
        Ok(Event::ThemeUpdated(tokens)) = events.recv() => {
            renderer.sync_theme(*tokens);
        }
    }

    Ok(())
}
