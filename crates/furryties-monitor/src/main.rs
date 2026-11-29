//! `furryties-monitor` — FurrytiesOS real-time hardware & process monitor binary.

use anyhow::Result;
use clap::Parser;
use furryties_ipc::app_types::ServiceState;
use furryties_ipc::client::{ClientConfig, IpcClient};
use furryties_ipc::protocol::Request;
use furryties_ipc::resolve_daemon_socket_path;
use furryties_monitor::export::ExportFormat;
use furryties_monitor::ui::MonitorTab;
use furryties_monitor::MonitorApp;
use std::path::PathBuf;
use std::time::Duration;
use tracing::{info, warn};

/// Command-line flags for `furryties-monitor`.
#[derive(Debug, Parser)]
#[command(name = "furryties-monitor", about = "FurrytiesOS real-time hardware & process monitor")]
struct Cli {
    /// Initial active tab (overview, gpu, processes, storage-net, alerts).
    #[arg(long, default_value = "overview")]
    tab: MonitorTab,

    /// Polling interval in milliseconds for process/local fallback refresh.
    #[arg(long, default_value_t = 1000)]
    interval_ms: u64,

    /// Optional file path to write a one-shot diagnostic export and exit.
    #[arg(long)]
    export: Option<PathBuf>,

    /// Format for `--export` (csv, json, markdown).
    #[arg(long, default_value = "markdown")]
    format: ExportFormat,

    /// Print a single headless diagnostics snapshot and exit.
    #[arg(long)]
    headless_snapshot: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furryties_monitor=info".into()),
        )
        .init();

    let cli = Cli::parse();
    let mut app = MonitorApp::new();
    app.select_tab(cli.tab);

    // Warm initial local sample so even disconnected sessions render immediate telemetry.
    let _ = app.poll_local(1.0);

    if let Some(export_path) = cli.export {
        let bytes = app.export_to_file(&export_path, cli.format)?;
        info!(path = %export_path.display(), bytes, "wrote diagnostic export");
        return Ok(());
    }

    if cli.headless_snapshot {
        let active = app.alerts.active_alerts();
        let md = furryties_monitor::export::export_diagnostics_markdown(
            &app.history,
            &app.processes,
            &active,
            app.ui_state.resolution,
        );
        println!("{md}");
        return Ok(());
    }

    let sock = resolve_daemon_socket_path();
    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();
    let mut ticker = tokio::time::interval(Duration::from_millis(cli.interval_ms.max(200)));

    let batch = app.render_frame(1280.0, 800.0);
    info!(
        processes = app.processes.len(),
        commands = batch.commands.len(),
        "furryties-monitor initialized"
    );

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("furryties-monitor shutting down");
                break;
            }
            _ = ticker.tick() => {
                let dt = cli.interval_ms.max(200) as f64 / 1000.0;
                let fired = app.poll_local(dt);
                for ev in fired {
                    let notif = ev.to_notification();
                    if let Err(err) = client.request(Request::PushNotification(notif)).await {
                        warn!(%err, "failed to push monitor alert over IPC");
                    }
                }
                let _frame = app.render_frame(1280.0, 800.0);
            }
            ev_res = events.recv() => {
                match ev_res {
                    Ok(ev) => {
                        let fired = app.handle_ipc_event(ev);
                        for alert in fired {
                            let _ = client.request(Request::PushNotification(alert.to_notification())).await;
                        }
                        let _frame = app.render_frame(1280.0, 800.0);
                    }
                    Err(err) => {
                        app.ui_state.telemetry_state = ServiceState::Error(format!(
                            "IPC stream interrupted: {err}"
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}
