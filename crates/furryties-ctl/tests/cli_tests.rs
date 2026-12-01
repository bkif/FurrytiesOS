//! Integration tests for `furryties-ctl`: CLI grammar, formatters, ANSI swatches,
//! offline theme preview, doctor checks, completions, and live IPC roundtrips.

use clap::Parser;
use furryties_ctl::cli::{Cli, Command, ShellKind};
use furryties_ctl::commands::apps::parse_setting_value;
use furryties_ctl::commands::execute;
use furryties_ctl::commands::system::generate_completions;
use furryties_ctl::format::colors::{parse_hex_rgb, ColorConfig};
use furryties_ctl::format::table::{render_grid_table, render_kv_table, render_sparkline, visible_width};
use furryties_ipc::app_types::SettingValue;
use furryties_ipc::protocol::{Request, Response};
use furryties_ipc::server::IpcServer;
use furryties_ipc::types::{PerformanceProfile, SystemStatus};
use std::sync::Arc;

#[test]
fn cli_parses_all_major_subcommands() {
    let c1 = Cli::try_parse_from(["furryties-ctl", "mode", "gaming"]).unwrap();
    assert!(matches!(
        c1.command,
        Command::Mode {
            profile: PerformanceProfile::Gaming
        }
    ));

    let c2 = Cli::try_parse_from([
        "furryties-ctl", "--json", "glass", "--blur-radius", "24", "--tint-alpha", "0.72",
    ])
    .unwrap();
    assert!(c2.json);
    assert!(matches!(c2.command, Command::Glass { blur_radius: Some(24.0), .. }));

    let c3 = Cli::try_parse_from(["furryties-ctl", "pkg", "query", "mesa", "--aur"]).unwrap();
    assert!(matches!(c3.command, Command::Pkg { .. }));

    let c4 = Cli::try_parse_from(["furryties-ctl", "ai", "ask", "check thermals"]).unwrap();
    assert!(matches!(c4.command, Command::Ai { .. }));

    let c5 = Cli::try_parse_from([
        "furryties-ctl",
        "wallpaper",
        "set",
        "/usr/share/backgrounds/furryties/default.mp4",
    ])
    .unwrap();
    assert!(matches!(c5.command, Command::Wallpaper { .. }));

    let c6 = Cli::try_parse_from(["furryties-ctl", "wallpaper", "pause"]).unwrap();
    assert!(matches!(c6.command, Command::Wallpaper { .. }));

    let c7 = Cli::try_parse_from(["furryties-ctl", "wallpaper", "resume"]).unwrap();
    assert!(matches!(c7.command, Command::Wallpaper { .. }));

    let c8 = Cli::try_parse_from([
        "furryties-ctl",
        "wallpaper",
        "/usr/share/backgrounds/furryties/default.mp4",
    ])
    .unwrap();
    assert!(matches!(
        c8.command,
        Command::Wallpaper {
            path: Some(_),
            action: None
        }
    ));

    let c9 = Cli::try_parse_from([
        "furryties-ctl",
        "notify",
        "Build",
        "FurrytiesOS ready",
        "--urgency",
        "critical",
    ])
    .unwrap();
    assert!(matches!(c9.command, Command::Notify { .. }));

    let c10 = Cli::try_parse_from(["furryties-ctl", "workspaces", "switch", "2"]).unwrap();
    assert!(matches!(c10.command, Command::Workspaces { action: Some(_) }));

    let c11 = Cli::try_parse_from([
        "furryties-ctl",
        "outputs",
        "--set-scale",
        "Virtual-1",
        "--scale",
        "1.25",
    ])
    .unwrap();
    assert!(matches!(
        c11.command,
        Command::Outputs {
            set_scale: Some(_),
            scale: Some(_)
        }
    ));

    assert_eq!(parse_setting_value("true"), SettingValue::Bool(true));
    assert_eq!(parse_setting_value("42"), SettingValue::Int(42));
    assert_eq!(parse_setting_value("1.48"), SettingValue::Float(1.48));
    assert_eq!(parse_setting_value("ch-fr"), SettingValue::Text("ch-fr".into()));
}

#[test]
fn formatters_colors_tables_and_completions() {
    assert_eq!(parse_hex_rgb("#D0BCFF"), Some((0xD0, 0xBC, 0xFF)));
    let cc = ColorConfig::enabled();
    let sw = cc.swatch("#81C995");
    assert!(sw.contains("#81C995"));
    assert_eq!(visible_width(&cc.bold("Furryties")), 9);
    assert_eq!(render_sparkline(&[0.0, 0.5, 1.0]), "▁▅█");

    let kv = render_kv_table("Status", &[("Profile", cc.bold("dev-ai"))]);
    assert!(kv.contains("Status") && kv.contains("dev-ai"));

    let grid = render_grid_table(
        &["ID", "Name"],
        &[vec!["1".into(), "Main".into()], vec!["2".into(), "Code".into()]],
    );
    assert!(grid.contains("Main") && grid.contains("Code"));

    assert!(generate_completions(ShellKind::Bash).contains("complete -F"));
    assert!(generate_completions(ShellKind::Zsh).contains("#compdef furryties-ctl"));
    assert!(generate_completions(ShellKind::Fish).contains("complete -c furryties-ctl"));
}

#[tokio::test]
async fn live_ipc_roundtrip_status_theme_info_and_doctor() {
    let dir = std::env::temp_dir().join(format!("furryties-ctl-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("furrytiesd.sock");

    let server = IpcServer::new(&sock, furryties_ipc::protocol::WireFormat::Json);
    let server_handle = tokio::spawn(async move {
        let _ = server
            .run(Arc::new(|req| async move {
                match req {
                    Request::Ping => Response::Pong { uptime_secs: 99 },
                    Request::GetStatus => Response::Status(Box::new(SystemStatus::default())),
                    Request::SetProfile(_) => Response::Ok,
                    _ => Response::Ok,
                }
            }))
            .await;
    });

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let cli_status = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        sock.to_str().unwrap(),
        "--no-color",
        "status",
    ])
    .unwrap();
    let out_status = execute(cli_status).await.unwrap();
    assert!(out_status.contains("FurrytiesOS System Status"));

    let cli_doctor = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        sock.to_str().unwrap(),
        "--json",
        "doctor",
    ])
    .unwrap();
    let out_doctor = execute(cli_doctor).await.unwrap();
    assert!(out_doctor.contains("furrytiesd IPC") && out_doctor.contains("uptime 99s"));

    let cli_theme_offline = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        dir.join("missing.sock").to_str().unwrap(),
        "--no-color",
        "theme",
        "--seed",
        "#6750A4",
        "--swatches",
    ])
    .unwrap();
    let out_theme = execute(cli_theme_offline).await.unwrap();
    assert!(out_theme.contains("FurrytiesOS Matugen HCT Palette"));

    let cli_wp = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        sock.to_str().unwrap(),
        "--json",
        "wallpaper",
        "/usr/share/backgrounds/furryties/default.mp4",
    ])
    .unwrap();
    let out_wp = execute(cli_wp).await.unwrap();
    assert!(out_wp.contains("\"kind\": \"live video\"") && out_wp.contains("default.mp4"));

    let cli_mode = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        sock.to_str().unwrap(),
        "--no-color",
        "mode",
        "gaming",
    ])
    .unwrap();
    let out_mode = execute(cli_mode).await.unwrap();
    assert!(out_mode.to_lowercase().contains("gaming"));

    let cli_info = Cli::try_parse_from(["furryties-ctl", "--json", "info"]).unwrap();
    let out_info = execute(cli_info).await.unwrap();
    assert!(out_info.contains("FurrytiesOS"));

    let cli_watch = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        sock.to_str().unwrap(),
        "--no-color",
        "status",
        "--watch",
        "--interval-ms",
        "100",
        "--count",
        "2",
    ])
    .unwrap();
    let out_watch = execute(cli_watch).await.unwrap();
    assert_eq!(out_watch.matches("FurrytiesOS System Status").count(), 2);

    server_handle.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wallpaper_set_offline_persists_theme_toml_without_socket_error() {
    let dir = std::env::temp_dir().join(format!("furryties-ctl-wp-offline-{}", uuid::Uuid::new_v4()));
    let cfg_home = dir.join("config");
    std::fs::create_dir_all(&cfg_home).unwrap();
    let prev_xdg = std::env::var_os("XDG_CONFIG_HOME");
    std::env::set_var("XDG_CONFIG_HOME", &cfg_home);

    let cli_wp = Cli::try_parse_from([
        "furryties-ctl",
        "--socket",
        dir.join("missing.sock").to_str().unwrap(),
        "--json",
        "wallpaper",
        "set",
        "/usr/share/backgrounds/furryties/furryties-03.mp4",
    ])
    .unwrap();
    let out = execute(cli_wp).await.expect("offline wallpaper set should persist cleanly");
    assert!(out.contains("furryties-03.mp4"));
    assert!(out.contains("\"persisted\": true"));

    let saved = std::fs::read_to_string(cfg_home.join("furryties/theme.toml")).unwrap();
    assert!(saved.contains("furryties-03.mp4"));
    assert!(saved.contains("#E8A2B8"));

    match prev_xdg {
        Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
        None => std::env::remove_var("XDG_CONFIG_HOME"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}
