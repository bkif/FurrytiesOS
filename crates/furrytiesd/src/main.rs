//! `furrytiesd` — FurrytiesOS hardware telemetry, profile, D-Bus, audio, and theme daemon.

use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furrytiesd=info,furryties_ipc=info".into()),
        )
        .init();

    furrytiesd::daemon::run_daemon().await
}
