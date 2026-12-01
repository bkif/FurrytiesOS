//! Core `furrytiesd` daemon runtime wiring `DaemonConfig` hot-reload, structured
//! `IpcRouter`, multi-rate telemetry loops (1 Hz CPU/RAM/GPU, 2 Hz disk/net,
//! 0.2 Hz thermals/battery), atomic profiles, and graceful SIGINT/SIGTERM cleanup.

use crate::audio;
use crate::config::{resolve_config_path, ConfigWatcher, DaemonConfig};
use crate::dbus;
use crate::profiles::{ProfileManager, SystemProfileExecutor};
use crate::state::SharedDaemonState;
use crate::telemetry::aggregator::{TelemetryAggregator, TelemetryAnomaly};
use anyhow::Result;
use furryties_ipc::peer::AccessPolicy;
use furryties_ipc::protocol::{Event, Request, Response, WireFormat};
use furryties_ipc::resolve_daemon_socket_path;
use furryties_ipc::router::IpcRouter;
use furryties_ipc::server::{IpcServer, ServerConfig};
use furryties_ipc::types::{NotificationPayload, NotificationUrgency, PerformanceProfile};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

/// Runs the `furrytiesd` system daemon until `SIGINT` or `SIGTERM`.
pub async fn run_daemon() -> Result<()> {
    let config_path = resolve_config_path();
    let mut watcher = ConfigWatcher::new(&config_path);
    let initial_cfg = watcher.current().clone();
    let socket_path = resolve_daemon_socket_path();

    info!(
        path = %socket_path.display(),
        config = %config_path.display(),
        "starting furrytiesd"
    );

    let wire_format = if initial_cfg.enable_bincode_wire {
        WireFormat::Bincode
    } else {
        WireFormat::Json
    };

    let mut server_cfg = ServerConfig::new(&socket_path, wire_format);
    server_cfg.access_policy = AccessPolicy::system_daemon();
    server_cfg.socket_mode = Some(0o666);

    let server = Arc::new(IpcServer::with_config(server_cfg));
    let shared = SharedDaemonState::with_config_path(
        server.event_sender(),
        initial_cfg.clone(),
        config_path.clone(),
    );
    let profile_mgr = Arc::new(Mutex::new(ProfileManager::new(Box::new(
        if initial_cfg.best_effort_profiles {
            SystemProfileExecutor::best_effort()
        } else {
            SystemProfileExecutor::strict()
        },
    ))));

    // Hydrate audio/network/bluetooth asynchronously so IPC binds immediately at boot
    let hydrate_state = shared.clone();
    let hydrate_cfg = initial_cfg.clone();
    tokio::spawn(async move {
        hydrate_initial_state(&hydrate_state, &hydrate_cfg).await;
    });

    // Multi-rate telemetry polling tasks
    spawn_telemetry_loops(shared.clone(), initial_cfg.clone());

    // Periodic config hot-reload watcher (every 2 seconds)
    let cfg_state = shared.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.tick().await;
        loop {
            tick.tick().await;
            if let Some(reloaded) = watcher.poll_reload() {
                info!("hot-reloaded furrytiesd configuration");
                cfg_state.inner.write().await.config = reloaded;
            }
        }
    });

    // Graceful shutdown on SIGINT and SIGTERM
    spawn_shutdown_signals(Arc::clone(&server));

    let handler_state = shared.clone();
    let handler_profiles = Arc::clone(&profile_mgr);
    let raw_handler = Arc::new(move |req: Request| {
        let st = handler_state.clone();
        let pm = Arc::clone(&handler_profiles);
        async move { handle_request(st, pm, req).await }
    });
    let router = Arc::new(IpcRouter::new(raw_handler));

    if let Err(err) = server.run(router).await {
        error!(?err, "furrytiesd IPC server exited with error");
        return Err(err.into());
    }
    Ok(())
}

async fn hydrate_initial_state(shared: &SharedDaemonState, cfg: &DaemonConfig) {
    let audio_state = audio::query_audio_state();
    let topo = audio::pipewire::query_topology();
    let network_state = if cfg.enable_dbus {
        tokio::time::timeout(
            Duration::from_secs(2),
            dbus::network_manager::query_network_state(),
        )
        .await
        .unwrap_or_else(|_| {
            warn!("NetworkManager D-Bus probe timed out; using safe fallback defaults");
            Default::default()
        })
    } else {
        Default::default()
    };
    let bt_state = if cfg.enable_dbus {
        tokio::time::timeout(
            Duration::from_secs(2),
            dbus::bluez::query_bluetooth_state(),
        )
        .await
        .unwrap_or_else(|_| {
            warn!("BlueZ D-Bus probe timed out; using safe fallback defaults");
            Default::default()
        })
    } else {
        Default::default()
    };

    let mut guard = shared.inner.write().await;
    guard.audio = audio_state;
    guard.mixer.apply_topology(topo);
    guard.network = network_state;
    guard.bluetooth = bt_state;
}

fn spawn_telemetry_loops(shared: SharedDaemonState, cfg: DaemonConfig) {
    let agg = Arc::new(Mutex::new(TelemetryAggregator::new(
        cfg.enable_nvidia,
        cfg.thermal_throttle_c,
    )));

    // 1 Hz fast loop: CPU, memory, GPU + anomaly checks
    let fast_state = shared.clone();
    let fast_agg = Arc::clone(&agg);
    let fast_ms = cfg.telemetry_interval_ms;
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(fast_ms));
        loop {
            interval.tick().await;
            let (metrics, anomalies) = {
                let mut a = fast_agg.lock().await;
                let m = a.sample_fast();
                let an = a.detect_anomalies(&m);
                (m, an)
            };
            {
                let mut guard = fast_state.inner.write().await;
                guard.metrics = metrics.clone();
            }
            fast_state.broadcast(Event::MetricsTick(metrics));
            for anomaly in anomalies {
                emit_anomaly_notification(&fast_state, anomaly).await;
            }
        }
    });

    // 2 Hz medium loop: per-disk IOPS & network throughput
    let io_state = shared.clone();
    let io_agg = Arc::clone(&agg);
    let io_ms = cfg.io_interval_ms;
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(io_ms));
        loop {
            interval.tick().await;
            let (disk_report, net_list) = {
                let mut a = io_agg.lock().await;
                a.sample_io()
            };
            {
                let mut guard = io_state.inner.write().await;
                guard.disks = disk_report.clone();
                if let Some(primary) = net_list.iter().find(|n| n.oper_up).or_else(|| net_list.first()) {
                    guard.network.interface = Some(primary.interface.clone());
                    guard.network.rx_bytes_s = primary.rx_bytes_s;
                    guard.network.tx_bytes_s = primary.tx_bytes_s;
                }
            }
            io_state.broadcast(Event::DiskUpdated(disk_report));
        }
    });

    // 0.2 Hz slow loop: thermals, hwmon fans, battery
    let slow_state = shared;
    let slow_agg = agg;
    let slow_ms = cfg.slow_interval_ms;
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(slow_ms));
        loop {
            interval.tick().await;
            let (thermals, battery) = {
                let mut a = slow_agg.lock().await;
                a.sample_slow()
            };
            {
                let mut guard = slow_state.inner.write().await;
                guard.thermals = thermals.clone();
                guard.battery = battery.clone();
            }
            slow_state.broadcast(Event::ThermalUpdated(thermals));
            slow_state.broadcast(Event::BatteryUpdated(battery));
        }
    });
}

async fn emit_anomaly_notification(state: &SharedDaemonState, anomaly: TelemetryAnomaly) {
    let (title, body) = match anomaly {
        TelemetryAnomaly::ThermalThrottle { highest_temp_c } => (
            "Thermal Throttling Detected",
            format!("Sensor temperature reached {highest_temp_c:.1}°C"),
        ),
        TelemetryAnomaly::MemoryPressure { avg10 } => (
            "High Memory Pressure",
            format!("Linux PSI memory stall avg10={avg10:.1}%"),
        ),
        TelemetryAnomaly::GpuVramCritical { used_mib, total_mib } => (
            "GPU VRAM Near Capacity",
            format!("{used_mib} / {total_mib} MiB allocated"),
        ),
        TelemetryAnomaly::LowBattery { capacity_percent } => (
            "Battery Critically Low",
            format!("Remaining charge: {capacity_percent:.0}%"),
        ),
    };
    let mut payload = NotificationPayload::new("furrytiesd", title, body);
    payload.urgency = NotificationUrgency::Critical;
    state.inner.write().await.push_notification(payload.clone());
    state.broadcast(Event::NotificationAdded(payload));
}

#[cfg(unix)]
fn spawn_shutdown_signals(server: Arc<IpcServer>) {
    tokio::spawn(async move {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(s) => Some(s),
            Err(err) => {
                warn!(?err, "failed to install SIGTERM handler");
                None
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("received SIGINT; shutting down furrytiesd");
            }
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                info!("received SIGTERM; shutting down furrytiesd");
            }
        }
        server.shutdown();
    });
}

#[cfg(not(unix))]
fn spawn_shutdown_signals(server: Arc<IpcServer>) {
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        server.shutdown();
    });
}

/// Dispatches a single IPC [`Request`] against `SharedDaemonState` and `ProfileManager`.
pub async fn handle_request(
    state: SharedDaemonState,
    profile_mgr: Arc<Mutex<ProfileManager>>,
    req: Request,
) -> Response {
    match req {
        Request::Ping => {
            let uptime = state.inner.read().await.started_at.elapsed().as_secs();
            Response::Pong {
                uptime_secs: uptime,
            }
        }
        Request::Heartbeat { client_timestamp_ms } => Response::HeartbeatAck {
            client_timestamp_ms,
            server_timestamp_ms: chrono::Utc::now().timestamp_millis().max(0) as u64,
        },
        Request::Subscribe => Response::Subscribed,
        Request::SubscribeTopics(topics) | Request::UnsubscribeTopics(topics) => {
            Response::SubscribedTopics(topics)
        }
        Request::GetStatus => Response::Status(Box::new(state.inner.read().await.snapshot())),
        Request::GetWorkspaces => Response::Workspaces(state.inner.read().await.workspaces.clone()),
        Request::GetOutputs => Response::Outputs(state.inner.read().await.outputs.clone()),
        Request::GetThermalZones => Response::ThermalZones(state.inner.read().await.thermals.clone()),
        Request::GetDiskMetrics => Response::DiskMetrics(state.inner.read().await.disks.clone()),
        Request::GetBatteryMetrics => Response::BatteryMetrics(state.inner.read().await.battery.clone()),
        Request::SetProfile(profile) => {
            let report = profile_mgr.lock().await.apply_atomic(profile);
            if report.committed {
                let (updated_glass, persist_job) = {
                    let mut guard = state.inner.write().await;
                    guard.profile = profile;
                    guard.settings.profile = profile;
                    guard.config.default_profile = profile;
                    // Adjust Liquid Glass blur shader quality hint per performance profile:
                    // Gaming trims blur radius for minimum frame latency, Silent trims GPU load,
                    // and DevAi uses the full Liquid Glass optical blur radius.
                    guard.theme.glass.blur_radius = match profile {
                        PerformanceProfile::Gaming => 10.0,
                        PerformanceProfile::DevAi => 18.0,
                        PerformanceProfile::Silent => 8.0,
                    };
                    guard.settings.glass = guard.theme.glass;
                    let job = guard
                        .config_path
                        .clone()
                        .map(|p| (p, guard.config.clone()));
                    (guard.theme.glass, job)
                };
                if let Some((path, cfg_snapshot)) = persist_job {
                    if let Err(err) = cfg_snapshot.save_atomic(&path) {
                        warn!(
                            path = %path.display(),
                            error = %err,
                            "failed to persist active profile to daemon config"
                        );
                    }
                }
                state.broadcast(Event::ProfileChanged(profile));
                state.broadcast(Event::GlassParamsUpdated(updated_glass));
                Response::Ok
            } else {
                Response::Error(format!(
                    "failed to apply profile '{profile}' (rolled back)"
                ))
            }
        }
        Request::ApplyTheme {
            wallpaper,
            seed_hex,
            dark_mode,
        } => {
            let result = if let Some(ref hex) = seed_hex {
                furryties_theme::theme_from_hex(hex, dark_mode).map(|mut tokens| {
                    tokens.wallpaper = wallpaper;
                    tokens
                })
            } else if let Some(wp) = wallpaper {
                match tokio::task::spawn_blocking(move || {
                    furryties_theme::theme_from_wallpaper_with_preset(&wp, dark_mode)
                })
                .await
                {
                    Ok(r) => r,
                    Err(err) => {
                        return Response::Error(format!("theme extraction task failed: {err}"));
                    }
                }
            } else {
                furryties_theme::theme_from_hex("#6750A4", dark_mode)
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
        Request::SetGlassParams(update) => {
            let updated_glass = {
                let mut guard = state.inner.write().await;
                update.apply_to(&mut guard.theme.glass);
                guard.settings.glass = guard.theme.glass;
                guard.theme.glass
            };
            state.broadcast(Event::GlassParamsUpdated(updated_glass));
            Response::GlassParams(updated_glass)
        }
        Request::SetKeymap(spec) => {
            {
                let mut guard = state.inner.write().await;
                guard.keymap = spec.clone();
                guard.settings.keymap = spec.clone();
            }
            state.broadcast(Event::KeymapChanged(spec.clone()));
            Response::Keymap(spec)
        }
        Request::SetWallpaper(path) => {
            let dark_mode = state.inner.read().await.theme.dark_mode;
            state.broadcast(Event::WallpaperChanged(path.clone()));
            let forward_path = path.clone();
            tokio::spawn(async move {
                for sock in furryties_ipc::compositor_socket_candidates() {
                    if sock.exists() {
                        if furryties_ipc::client::IpcClient::oneshot(
                            &sock,
                            Request::SetWallpaper(forward_path.clone()),
                            WireFormat::Json,
                            Duration::from_secs(2),
                        )
                        .await
                        .is_ok()
                        {
                            break;
                        }
                    }
                }
            });
            let theme_path = path.clone();
            if let Ok(Ok(tokens)) = tokio::task::spawn_blocking(move || {
                furryties_theme::theme_from_wallpaper_with_preset(&theme_path, dark_mode)
            })
            .await
            {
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
            match dbus::network_manager::connect_wifi(&ssid, password.as_deref()).await {
                Ok(net) => {
                    state.inner.write().await.network = net.clone();
                    state.broadcast(Event::NetworkChanged(net.clone()));
                    Response::Network(net)
                }
                Err(err) => Response::Error(err.to_string()),
            }
        }
        Request::DisconnectWifi => match dbus::network_manager::disconnect_wifi().await {
            Ok(net) => {
                state.inner.write().await.network = net.clone();
                state.broadcast(Event::NetworkChanged(net.clone()));
                Response::Network(net)
            }
            Err(err) => Response::Error(err.to_string()),
        },
        Request::ScanWifi => {
            let net = dbus::network_manager::query_network_state().await;
            state.inner.write().await.network = net.clone();
            state.broadcast(Event::NetworkChanged(net.clone()));
            Response::Network(net)
        }
        Request::SetBluetoothPower { powered } => {
            let bt = dbus::bluez::set_bluetooth_power(powered).await;
            state.inner.write().await.bluetooth = bt.clone();
            state.broadcast(Event::BluetoothChanged(bt.clone()));
            Response::Bluetooth(bt)
        }
        Request::ConnectBluetooth { address } => {
            match dbus::bluez::connect_device(&address).await {
                Ok(bt) => {
                    state.inner.write().await.bluetooth = bt.clone();
                    state.broadcast(Event::BluetoothChanged(bt.clone()));
                    Response::Bluetooth(bt)
                }
                Err(err) => Response::Error(err.to_string()),
            }
        }
        Request::PushNotification(payload) => {
            state.inner.write().await.push_notification(payload.clone());
            state.broadcast(Event::NotificationAdded(payload));
            Response::Ok
        }
        Request::DismissNotification { id } => {
            if state.inner.write().await.dismiss_notification(id) {
                state.broadcast(Event::NotificationDismissed(id));
            }
            Response::Ok
        }
        Request::PublishWorkspaces(workspaces) => {
            state.inner.write().await.workspaces = workspaces.clone();
            state.broadcast(Event::WorkspacesChanged(workspaces));
            Response::Ok
        }
        Request::GetSettings => Response::Settings(Box::new(state.inner.read().await.settings.clone())),
        Request::ApplySettings(patch) => {
            let snap = state.inner.write().await.apply_settings_patch(patch);
            state.broadcast(Event::SettingsChanged(Box::new(snap.clone())));
            Response::Settings(Box::new(snap))
        }
        Request::PublishCodeDiagnostics(diag) => {
            state.broadcast(Event::CodeDiagnosticsUpdated(diag));
            Response::Ok
        }
        Request::CompositorCommand(_)
        | Request::QueryPackages(_)
        | Request::PlanPackageTransaction { .. }
        | Request::AiPrompt(_)
        | Request::AiCancel { .. }
        | Request::AiListModels
        | Request::CodeOpenFile(_) => Response::Ok,
    }
}

/// Helper returning default config path for diagnostics/tests.
pub fn default_config_path() -> PathBuf {
    resolve_config_path()
}
