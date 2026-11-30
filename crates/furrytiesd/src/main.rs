//! `furrytiesd` — FurrytiesOS hardware telemetry, profile, D-Bus, audio, and theme daemon.

use anyhow::Result;
use chrono::Utc;
use furrytiesd::battery_care::{probe_power_supply, BatteryCareController};
use furrytiesd::supervisor::ServiceSupervisor;
use std::path::Path;
use std::time::Duration;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furrytiesd=info,furryties_ipc=info".into()),
        )
        .init();

    // Background user-service health supervisor and battery charge-care watcher.
    tokio::spawn(async {
        let mut supervisor = ServiceSupervisor::with_default_desktop_services();
        let mut battery_care = BatteryCareController::default();
        let summary = supervisor.health_summary();
        info!(
            supervised_services = summary.total_services,
            charge_mode = ?battery_care.policy.charge_mode,
            "initialized furrytiesd service supervisor and battery care controller"
        );
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            let now = Utc::now();
            supervisor.mark_healthy_if_stable(now, 30);
            let _due = supervisor.poll_due_restarts(now);
            if let Some(snap) = probe_power_supply(Path::new("/sys/class/power_supply")) {
                let events = battery_care.evaluate(&snap);
                if !events.is_empty() {
                    info!(count = events.len(), battery = %snap.battery_name, "battery care evaluated events");
                }
            }
        }
    });

    furrytiesd::daemon::run_daemon().await
}
