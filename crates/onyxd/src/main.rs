//! `onyxd` — Onyx OS hardware telemetry, profile, D-Bus, audio, and theme daemon.

use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyxd=info,onyx_ipc=info".into()),
        )
        .init();

    onyxd::daemon::run_daemon().await
}
