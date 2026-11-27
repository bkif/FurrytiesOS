//! `onyx-ctl` — Onyx OS command-line control utility.

mod format;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use onyx_ipc::client::IpcClient;
use onyx_ipc::protocol::{Request, Response, WireFormat};
use onyx_ipc::resolve_daemon_socket_path;
use onyx_ipc::types::{NotificationPayload, PerformanceProfile};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(name = "onyx-ctl", version, about = "Onyx OS system & desktop control CLI")]
struct Cli {
    /// Override the onyxd Unix socket path.
    #[arg(long, global = true)]
    socket: Option<PathBuf>,

    /// Emit raw JSON output instead of human-readable tables.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Display live hardware telemetry, audio, network, and active profile.
    Status,
    /// Extract a Matugen HCT theme from a wallpaper or hex seed and broadcast it.
    Theme {
        /// Path to a wallpaper image (PNG/JPEG).
        wallpaper: Option<PathBuf>,
        /// Explicit hex seed color (e.g. #6750A4).
        #[arg(long)]
        seed: Option<String>,
        /// Generate a Light mode palette instead of Dark mode.
        #[arg(long)]
        light: bool,
    },
    /// Switch active performance profile (gaming | dev-ai | silent).
    Mode {
        profile: PerformanceProfile,
    },
    /// Set desktop wallpaper and trigger live HCT color extraction.
    Wallpaper {
        path: PathBuf,
    },
    /// Send a desktop notification to onyx-shell.
    Notify {
        title: String,
        body: String,
    },
    /// List active compositor workspaces and windows.
    Workspaces,
    /// Print Onyx OS hardware, kernel, and compositor summary.
    Info,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let sock = cli.socket.unwrap_or_else(resolve_daemon_socket_path);
    let timeout = Duration::from_secs(4);

    match cli.command {
        Command::Status => {
            let resp = IpcClient::oneshot(&sock, Request::GetStatus, WireFormat::Json, timeout)
                .await
                .with_context(|| format!("failed to query onyxd at {}", sock.display()))?;
            if let Response::Status(st) = resp {
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&st)?);
                } else {
                    println!("=== Onyx OS System Status ===");
                    println!("Profile   : {}", st.profile);
                    println!(
                        "CPU       : {:5.1}% ({} MHz, gov: {}, load: {:.2} {:.2} {:.2})",
                        st.metrics.cpu.total_usage_percent,
                        st.metrics.cpu.avg_freq_mhz,
                        st.metrics.cpu.governor,
                        st.metrics.cpu.load_avg_1m,
                        st.metrics.cpu.load_avg_5m,
                        st.metrics.cpu.load_avg_15m,
                    );
                    println!(
                        "Memory    : {:.1} / {:.1} GiB ({:.1}%)",
                        st.metrics.memory.used_kib as f64 / 1_048_576.0,
                        st.metrics.memory.total_kib as f64 / 1_048_576.0,
                        st.metrics.memory.usage_percent(),
                    );
                    println!(
                        "GPU       : {} ({:.0}% | {}/{} MiB | {:.0}C | {:.1}W)",
                        st.metrics.gpu.name,
                        st.metrics.gpu.utilization_percent,
                        st.metrics.gpu.vram_used_mib,
                        st.metrics.gpu.vram_total_mib,
                        st.metrics.gpu.temperature_c,
                        st.metrics.gpu.power_draw_watts,
                    );
                    println!(
                        "Audio     : {:.0}%{}",
                        st.audio.sink_volume * 100.0,
                        if st.audio.sink_muted { " [MUTED]" } else { "" }
                    );
                    println!(
                        "Theme     : seed {} ({})",
                        st.theme.seed_hex,
                        if st.theme.dark_mode { "dark" } else { "light" }
                    );
                }
            }
        }
        Command::Theme {
            wallpaper,
            seed,
            light,
        } => {
            let req = Request::ApplyTheme {
                wallpaper: wallpaper.clone(),
                seed_hex: seed.clone(),
                dark_mode: !light,
            };
            match IpcClient::oneshot(&sock, req, WireFormat::Json, timeout).await {
                Ok(Response::Theme(tokens)) => {
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&tokens)?);
                    } else {
                        println!(
                            "Applied theme seed={} primary={} surface={}",
                            tokens.seed_hex, tokens.primary, tokens.surface
                        );
                    }
                }
                Ok(_) => println!("Theme updated."),
                Err(_) => {
                    // Offline preview fallback using onyx-theme directly
                    let tokens = if let Some(wp) = wallpaper {
                        onyx_theme::theme_from_wallpaper(&wp, !light)?
                    } else {
                        onyx_theme::theme_from_hex(seed.as_deref().unwrap_or("#6750A4"), !light)?
                    };
                    println!("{}", serde_json::to_string_pretty(&tokens)?);
                }
            }
        }
        Command::Mode { profile } => {
            IpcClient::oneshot(&sock, Request::SetProfile(profile), WireFormat::Json, timeout)
                .await
                .context("failed to switch profile")?;
            println!("Switched Onyx OS performance profile to '{profile}'.");
        }
        Command::Wallpaper { path } => {
            IpcClient::oneshot(&sock, Request::SetWallpaper(path.clone()), WireFormat::Json, timeout)
                .await
                .context("failed to set wallpaper")?;
            println!("Wallpaper updated to {}", path.display());
        }
        Command::Notify { title, body } => {
            let payload = NotificationPayload::new("onyx-ctl", title, body);
            IpcClient::oneshot(
                &sock,
                Request::PushNotification(payload),
                WireFormat::Json,
                timeout,
            )
            .await
            .context("failed to push notification")?;
            println!("Notification dispatched.");
        }
        Command::Workspaces => {
            let resp =
                IpcClient::oneshot(&sock, Request::GetWorkspaces, WireFormat::Json, timeout)
                    .await
                    .context("failed to query workspaces")?;
            if let Response::Workspaces(list) = resp {
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                } else {
                    for ws in list {
                        let marker = if ws.active { "*" } else { " " };
                        println!(
                            "[{marker}] Workspace {} ({}) — {} window(s)",
                            ws.id,
                            ws.layout,
                            ws.windows.len()
                        );
                    }
                }
            }
        }
        Command::Info => {
            let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .unwrap_or_else(|_| "unknown".into());
            let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
                .unwrap_or_else(|_| "onyx".into());
            println!("Onyx OS v{}", env!("CARGO_PKG_VERSION"));
            println!("Host       : {}", host.trim());
            println!("Kernel     : {}", kernel.trim());
            println!("Compositor : onyx-compositor (Wayland / Liquid Glass)");
            println!("Keymap     : ch-fr (Swiss French)");
            println!("IPC Socket : {}", sock.display());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_subcommands() {
        let cli = Cli::try_parse_from(["onyx-ctl", "mode", "gaming"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Mode {
                profile: PerformanceProfile::Gaming
            }
        ));
    }
}
