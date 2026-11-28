//! `onyx-shell` — Onyx OS Liquid Glass desktop shell (`wlr-layer-shell` host).

use anyhow::Result;
use onyx_ipc::client::{ClientConfig, IpcClient};
use onyx_ipc::protocol::{Request, Response};
use onyx_ipc::{resolve_compositor_socket_path, resolve_daemon_socket_path};
use onyx_shell::shell_state::{ShellEffect, ShellState};
use onyx_ui::renderer::pipeline::RenderBatch;
use std::time::Duration;
use tracing::{info, warn};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_shell=info".into()),
        )
        .init();

    let daemon_sock = resolve_daemon_socket_path();
    let comp_sock = resolve_compositor_socket_path();
    info!(
        daemon = %daemon_sock.display(),
        compositor = %comp_sock.display(),
        "starting onyx-shell"
    );

    let daemon_client = IpcClient::connect(ClientConfig::new(&daemon_sock));
    let comp_client = IpcClient::connect(ClientConfig::new(&comp_sock));
    let mut daemon_events = daemon_client.subscribe_events();
    let mut comp_events = comp_client.subscribe_events();

    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    match daemon_client.request(Request::GetStatus).await {
        Ok(Response::Status(s)) => shell.apply_initial_status(*s),
        Ok(_) => shell.mark_hardware_fallback("unexpected initial status response"),
        Err(err) => {
            warn!(error = %err, "onyxd unavailable at startup; entering fallback mode");
            shell.mark_hardware_fallback(format!("onyxd unreachable: {err}"));
        }
    }

    let mut batch = RenderBatch::new();
    let mut frame_tick = tokio::time::interval(Duration::from_millis(16));

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("onyx-shell shutting down");
                break;
            }
            Ok(ev) = daemon_events.recv() => {
                shell.handle_ipc_event(ev);
            }
            Ok(ev) = comp_events.recv() => {
                shell.handle_ipc_event(ev);
            }
            _ = frame_tick.tick() => {
                shell.step_and_render(1.0 / 60.0, &mut batch);
                for effect in shell.drain_effects() {
                    match effect {
                        ShellEffect::SendDaemonRequest(req) => {
                            let _ = daemon_client.request(req).await;
                        }
                        ShellEffect::SendCompositorRequest(req) => {
                            let _ = comp_client.request(req).await;
                        }
                        ShellEffect::SpawnProcess(argv) => {
                            if let Some((bin, args)) = argv.split_first() {
                                let _ = tokio::process::Command::new(bin).args(args).spawn();
                            }
                        }
                        ShellEffect::CopyToClipboard(text) => {
                            shell.launcher.clipboard.push_text(text, "onyx-shell");
                        }
                    }
                }
            }
        }
    }

    Ok(())
}
