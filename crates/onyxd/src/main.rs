//! `onyxd` — Onyx OS hardware telemetry, profile, D-Bus, audio, and theme daemon.

mod audio;
mod config;
mod dbus;
mod profiles;
mod state;
mod telemetry;

use crate::state::SharedDaemonState;
use crate::telemetry::TelemetryCollector;
use anyhow::Result;
use onyx_ipc::protocol::{Event, Request, Response, WireFormat};
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::server::IpcServer;
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyxd=info,onyx_ipc=info".into()),
        )
        .init();

    let socket_path = resolve_daemon_socket_path();
    info!(path = %socket_path.display(), "starting onyxd");

    let server = Arc::new(IpcServer::new(&socket_path, WireFormat::Json));
    let shared = SharedDaemonState::new(server.event_sender());

    // Initial state hydration
    {
        let mut guard = shared.inner.write().await;
        guard.audio = audio::query_audio_state();
        guard.network = dbus::network::query_network_state().await;
        guard.bluetooth = dbus::bluetooth::query_bluetooth_state().await;
    }

    // Periodic 1 Hz hardware telemetry collector
    let telemetry_state = shared.clone();
    tokio::spawn(async move {
        let mut collector = TelemetryCollector::new();
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            interval.tick().await;
            let metrics = collector.sample();
            {
                let mut guard = telemetry_state.inner.write().await;
                guard.metrics = metrics.clone();
            }
            telemetry_state.broadcast(Event::MetricsTick(metrics));
        }
    });

    // Graceful shutdown on SIGINT/SIGTERM
    let server_sd = Arc::clone(&server);
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        info!("received shutdown signal");
        server_sd.shutdown();
    });

    let handler_state = shared.clone();
    let handler = Arc::new(move |req: Request| {
        let st = handler_state.clone();
        async move { handle_request(st, req).await }
    });

    if let Err(err) = server.run(handler).await {
        error!(?err, "onyxd IPC server exited with error");
        return Err(err.into());
    }
    Ok(())
}

async fn handle_request(state: SharedDaemonState, req: Request) -> Response {
    match req {
        Request::Ping => {
            let uptime = state.inner.read().await.started_at.elapsed().as_secs();
            Response::Pong {
                uptime_secs: uptime,
            }
        }
        Request::Subscribe => Response::Subscribed,
        Request::GetStatus => Response::Status(Box::new(state.inner.read().await.snapshot())),
        Request::GetWorkspaces => Response::Workspaces(state.inner.read().await.workspaces.clone()),
        Request::SetProfile(profile) => {
            profiles::apply_profile(profile);
            state.inner.write().await.profile = profile;
            state.broadcast(Event::ProfileChanged(profile));
            Response::Ok
        }
        Request::ApplyTheme {
            wallpaper,
            seed_hex,
            dark_mode,
        } => {
            let result = if let Some(ref wp) = wallpaper {
                onyx_theme::theme_from_wallpaper(wp, dark_mode)
            } else if let Some(ref hex) = seed_hex {
                onyx_theme::theme_from_hex(hex, dark_mode)
            } else {
                onyx_theme::theme_from_hex("#6750A4", dark_mode)
            };

            match result {
                Ok(tokens) => {
                    state.inner.write().await.theme = tokens.clone();
                    state.broadcast(Event::ThemeUpdated(Box::new(tokens.clone())));
                    Response::Theme(Box::new(tokens))
                }
                Err(err) => Response::Error(err.to_string()),
            }
        }
        Request::SetWallpaper(path) => {
            let dark_mode = state.inner.read().await.theme.dark_mode;
            state.broadcast(Event::WallpaperChanged(path.clone()));
            if let Ok(tokens) = onyx_theme::theme_from_wallpaper(&path, dark_mode) {
                state.inner.write().await.theme = tokens.clone();
                state.broadcast(Event::ThemeUpdated(Box::new(tokens)));
            }
            Response::Ok
        }
        Request::SetVolume {
            target,
            level,
            muted,
        } => {
            let audio_state = audio::set_audio(target, level, muted);
            state.inner.write().await.audio = audio_state.clone();
            state.broadcast(Event::AudioChanged(audio_state.clone()));
            Response::Audio(audio_state)
        }
        Request::SetBrightness { level } => {
            let clamped = level.clamp(0.05, 1.0);
            state.inner.write().await.brightness = clamped;
            state.broadcast(Event::BrightnessChanged(clamped));
            Response::Ok
        }
        Request::ConnectWifi { ssid, password } => {
            match dbus::network::connect_wifi(&ssid, password.as_deref()).await {
                Ok(net) => {
                    state.inner.write().await.network = net.clone();
                    state.broadcast(Event::NetworkChanged(net.clone()));
                    Response::Network(net)
                }
                Err(err) => Response::Error(err.to_string()),
            }
        }
        Request::ScanWifi => {
            let net = dbus::network::query_network_state().await;
            state.inner.write().await.network = net.clone();
            state.broadcast(Event::NetworkChanged(net.clone()));
            Response::Network(net)
        }
        Request::SetBluetoothPower { powered } => {
            let bt = dbus::bluetooth::set_bluetooth_power(powered).await;
            state.inner.write().await.bluetooth = bt.clone();
            state.broadcast(Event::BluetoothChanged(bt.clone()));
            Response::Bluetooth(bt)
        }
        Request::PushNotification(payload) => {
            state.inner.write().await.push_notification(payload.clone());
            state.broadcast(Event::NotificationAdded(payload));
            Response::Ok
        }
        Request::PublishWorkspaces(workspaces) => {
            state.inner.write().await.workspaces = workspaces.clone();
            state.broadcast(Event::WorkspacesChanged(workspaces));
            Response::Ok
        }
        Request::CompositorCommand(_) => Response::Ok,
    }
}
