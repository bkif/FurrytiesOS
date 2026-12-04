//! `furryties-shell` — FurrytiesOS Liquid Glass desktop shell (`wlr-layer-shell` host).

use anyhow::Result;
use furryties_ipc::client::{ClientConfig, IpcClient};
use furryties_ipc::protocol::{Request, Response};
use furryties_ipc::{resolve_compositor_socket_path, resolve_daemon_socket_path};
use furryties_shell::shell_state::{ShellEffect, ShellState};
use furryties_ui::renderer::pipeline::RenderBatch;
use std::path::PathBuf;
use std::time::Duration;
use tracing::{info, warn};

/// Waits with bounded exponential backoff for the compositor's `WAYLAND_DISPLAY` socket at boot.
async fn wait_for_wayland_display(max_attempts: u32) -> bool {
    let Ok(display) = std::env::var("WAYLAND_DISPLAY") else {
        return false;
    };
    let socket_path = if display.starts_with('/') {
        PathBuf::from(&display)
    } else {
        let runtime_dir =
            std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".to_string());
        PathBuf::from(runtime_dir).join(&display)
    };
    let mut delay = Duration::from_millis(100);
    for attempt in 1..=max_attempts.max(1) {
        if socket_path.exists() {
            info!(wayland_socket = %socket_path.display(), attempt, "WAYLAND_DISPLAY socket ready");
            return true;
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(1));
    }
    warn!(
        wayland_socket = %socket_path.display(),
        "WAYLAND_DISPLAY socket did not appear within boot timeout; continuing in fallback mode"
    );
    false
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furryties_shell=info".into()),
        )
        .init();

    let daemon_sock = resolve_daemon_socket_path();
    let comp_sock = resolve_compositor_socket_path();
    info!(
        daemon = %daemon_sock.display(),
        compositor = %comp_sock.display(),
        "starting furryties-shell"
    );

    let _wayland_ready = wait_for_wayland_display(12).await;

    let daemon_client = IpcClient::connect(ClientConfig::new(&daemon_sock));
    let comp_client = IpcClient::connect(ClientConfig::new(&comp_sock));
    let mut daemon_events = daemon_client.subscribe_events();
    let mut comp_events = comp_client.subscribe_events();

    if let Err(err) = daemon_client
        .wait_ready_bounded(12, Duration::from_millis(100), Duration::from_secs(1))
        .await
    {
        warn!(socket = %daemon_sock.display(), error = %err, "furrytiesd IPC not yet ready after boot backoff");
    }
    if let Err(err) = comp_client
        .wait_ready_bounded(12, Duration::from_millis(100), Duration::from_secs(1))
        .await
    {
        warn!(socket = %comp_sock.display(), error = %err, "furryties-compositor IPC not yet ready after boot backoff");
    }

    let mut shell = ShellState::new("DP-1", 1920.0, 1080.0, 1.0);
    if shell.wallpaper.load_default_wallpaper() {
        if let Some(ref tex) = shell.wallpaper.decoded {
            info!(
                path = %tex.source_path.display(),
                width = tex.width,
                height = tex.height,
                "loaded default FurrytiesOS wallpaper texture"
            );
        }
    } else {
        info!("no default wallpaper image found on disk; using procedural gradient fallback");
    }

    let mut connected = false;
    for attempt in 1..=5u32 {
        match daemon_client.request(Request::GetStatus).await {
            Ok(Response::Status(s)) => {
                shell.apply_initial_status(*s);
                connected = true;
                break;
            }
            Ok(_) => {
                shell.mark_hardware_fallback("unexpected initial status response");
                connected = true;
                break;
            }
            Err(err) => {
                if attempt == 5 {
                    warn!(error = %err, "furrytiesd unavailable after boot retries; entering fallback mode");
                    shell.mark_hardware_fallback(format!("furrytiesd unreachable: {err}"));
                } else {
                    let backoff_ms = (150 * u64::from(attempt)).min(1000);
                    tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                }
            }
        }
    }
    if connected {
        info!("connected to furrytiesd and synchronized initial state");
    }

    if let Ok(Response::Outputs(outputs)) = comp_client.request(Request::GetOutputs).await {
        shell.apply_outputs(&outputs);
        info!(
            output = %shell.surfaces.output_name,
            width = shell.surfaces.output_width,
            height = shell.surfaces.output_height,
            scale = shell.surfaces.scale_factor,
            "synchronized shell geometry from furryties-compositor"
        );
    }
    if let Ok(Response::Workspaces(ws)) = comp_client.request(Request::GetWorkspaces).await {
        shell.handle_ipc_event(furryties_ipc::protocol::Event::WorkspacesChanged(ws));
    }

    let mut batch = RenderBatch::new();
    let mut frame_tick = tokio::time::interval(Duration::from_millis(16));

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("furryties-shell shutting down");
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
                                let mut cmd = tokio::process::Command::new(bin);
                                cmd.args(args);
                                configure_child_gui_env(&mut cmd);
                                if let Err(err) = cmd.spawn() {
                                    warn!(binary = %bin, error = %err, "failed to spawn desktop application");
                                }
                            }
                        }
                        ShellEffect::CopyToClipboard(text) => {
                            shell.launcher.clipboard.push_text(text, "furryties-shell");
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Ensures every GUI application spawned from `furryties-shell` (Dock, Launcher, Quick Actions)
/// inherits valid Wayland, XWayland, D-Bus, and toolkit environment variables.
fn configure_child_gui_env(cmd: &mut tokio::process::Command) {
    let wayland_display =
        std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".to_string());
    let x11_display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".to_string());
    let runtime_dir =
        std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".to_string());
    let current_desktop =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Furryties".to_string());
    let session_desktop =
        std::env::var("XDG_SESSION_DESKTOP").unwrap_or_else(|_| "furryties".to_string());

    cmd.env("WAYLAND_DISPLAY", wayland_display)
        .env("DISPLAY", x11_display)
        .env("XDG_RUNTIME_DIR", &runtime_dir)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", current_desktop)
        .env("XDG_SESSION_DESKTOP", session_desktop)
        .env("MOZ_ENABLE_WAYLAND", "1")
        .env("GDK_BACKEND", "wayland,x11,*")
        .env("QT_QPA_PLATFORM", "wayland;xcb")
        .env("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1")
        .env("SDL_VIDEODRIVER", "wayland")
        .env("CLUTTER_BACKEND", "wayland")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "auto");

    if let Ok(bus) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        if !bus.is_empty() {
            cmd.env("DBUS_SESSION_BUS_ADDRESS", bus);
        }
    } else {
        let candidate_bus = format!("{runtime_dir}/bus");
        if std::path::Path::new(&candidate_bus).exists() {
            cmd.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={candidate_bus}"));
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
                cmd.env(vm_key, val);
            }
        }
    }
}

