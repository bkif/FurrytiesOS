//! System telemetry status, profile switching, host info, doctor diagnostics,
//! and shell completion generation.

use crate::cli::ShellKind;
use crate::commands::CommandContext;
use crate::format::json::format_json;
use crate::format::table::{render_grid_table, render_kv_table};
use anyhow::{Context, Result};
use furryties_ipc::client::IpcClient;
use furryties_ipc::protocol::{Request, Response, WireFormat};
use furryties_ipc::types::PerformanceProfile;
use serde::Serialize;
use std::path::Path;

/// Streams live status snapshots at `interval_ms` intervals until `Ctrl+C` or `count` frames.
pub async fn cmd_status_watch(
    ctx: &CommandContext,
    detailed: bool,
    interval_ms: u64,
    count: Option<usize>,
) -> Result<String> {
    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(interval_ms.max(100)));
    let mut rendered = String::new();
    let max_frames = count.unwrap_or(usize::MAX);
    for idx in 0..max_frames {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = ticker.tick() => {
                let frame = cmd_status(ctx, detailed).await?;
                if count.is_some() {
                    rendered.push_str(&frame);
                } else {
                    if idx > 0 && !ctx.output.is_json() {
                        print!("\x1b[2J\x1b[H");
                    }
                    print!("{frame}");
                }
            }
        }
    }
    Ok(rendered)
}

pub async fn cmd_status(ctx: &CommandContext, detailed: bool) -> Result<String> {
    let resp = IpcClient::oneshot(&ctx.socket, Request::GetStatus, WireFormat::Json, ctx.timeout)
        .await
        .with_context(|| format!("failed to query furrytiesd at {}", ctx.socket.display()))?;

    let Response::Status(st) = resp else {
        anyhow::bail!("unexpected IPC response for GetStatus: {resp:?}");
    };

    if ctx.output.is_json() {
        return format_json(&st, ctx.output == crate::format::json::OutputMode::JsonCompact);
    }

    let cpu_ratio = (st.metrics.cpu.total_usage_percent / 100.0).clamp(0.0, 1.0);
    let mem_ratio = (st.metrics.memory.usage_percent() / 100.0).clamp(0.0, 1.0);
    let gpu_ratio = (st.metrics.gpu.utilization_percent / 100.0).clamp(0.0, 1.0);

    let mut rows = vec![
        ("Profile", ctx.colors.bold(&st.profile.to_string())),
        (
            "CPU",
            format!(
                "{} {:5.1}% ({} MHz, gov: {}, load {:.2} {:.2} {:.2})",
                ctx.colors.bar(cpu_ratio, 12),
                st.metrics.cpu.total_usage_percent,
                st.metrics.cpu.avg_freq_mhz,
                st.metrics.cpu.governor,
                st.metrics.cpu.load_avg_1m,
                st.metrics.cpu.load_avg_5m,
                st.metrics.cpu.load_avg_15m,
            ),
        ),
        (
            "Memory",
            format!(
                "{} {:.2} / {:.2} GiB ({:.1}%)",
                ctx.colors.bar(mem_ratio, 12),
                st.metrics.memory.used_kib as f64 / 1_048_576.0,
                st.metrics.memory.total_kib as f64 / 1_048_576.0,
                st.metrics.memory.usage_percent(),
            ),
        ),
        (
            "GPU",
            format!(
                "{} {} ({:.0}% | {}/{} MiB | {:.0}°C | {:.1}W)",
                ctx.colors.bar(gpu_ratio, 12),
                st.metrics.gpu.name,
                st.metrics.gpu.utilization_percent,
                st.metrics.gpu.vram_used_mib,
                st.metrics.gpu.vram_total_mib,
                st.metrics.gpu.temperature_c,
                st.metrics.gpu.power_draw_watts,
            ),
        ),
        (
            "Audio",
            format!(
                "{:.0}%{} ({})",
                st.audio.sink_volume * 100.0,
                if st.audio.sink_muted { " [MUTED]" } else { "" },
                st.audio.sink_name,
            ),
        ),
        (
            "Network",
            if st.network.connected {
                format!(
                    "{} ({}) RX {:.1} KiB/s TX {:.1} KiB/s",
                    st.network
                        .active_ssid
                        .as_deref()
                        .or(st.network.interface.as_deref())
                        .unwrap_or("connected"),
                    st.network.ip_address.as_deref().unwrap_or("no-ip"),
                    st.network.rx_bytes_s as f64 / 1024.0,
                    st.network.tx_bytes_s as f64 / 1024.0,
                )
            } else {
                "Disconnected".into()
            },
        ),
        (
            "Theme",
            format!(
                "{} ({})",
                ctx.colors.swatch(&st.theme.seed_hex),
                if st.theme.dark_mode { "dark" } else { "light" }
            ),
        ),
        ("Brightness", format!("{:.0}%", st.brightness * 100.0)),
    ];

    let mut out = render_kv_table("FurrytiesOS System Status", &rows);

    if detailed {
        if let Ok(Response::ThermalZones(th)) = IpcClient::oneshot(
            &ctx.socket,
            Request::GetThermalZones,
            WireFormat::Json,
            ctx.timeout,
        )
        .await
        {
            let zone_rows: Vec<Vec<String>> = th
                .zones
                .iter()
                .map(|z| {
                    vec![
                        z.name.clone(),
                        z.zone_type.clone(),
                        format!("{:.1}°C", z.temp_celsius),
                    ]
                })
                .collect();
            if !zone_rows.is_empty() {
                out.push('\n');
                out.push_str(&render_grid_table(
                    &["Thermal Zone", "Type", "Temperature"],
                    &zone_rows,
                ));
            }
        }
        if let Ok(Response::BatteryMetrics(bat)) = IpcClient::oneshot(
            &ctx.socket,
            Request::GetBatteryMetrics,
            WireFormat::Json,
            ctx.timeout,
        )
        .await
        {
            if bat.present {
                rows.clear();
                rows.push(("Battery", format!("{} ({})", bat.device_name, bat.status)));
                rows.push(("Capacity", format!("{:.1}%", bat.capacity_percent)));
                rows.push(("Power", format!("{:.1} W @ {:.2} V", bat.power_watts, bat.voltage_volts)));
                out.push('\n');
                out.push_str(&render_kv_table("Power Supply", &rows));
            }
        }
    }

    Ok(out)
}

pub async fn cmd_mode(ctx: &CommandContext, profile: PerformanceProfile) -> Result<String> {
    let resp = IpcClient::oneshot(
        &ctx.socket,
        Request::SetProfile(profile),
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to switch performance profile")?;

    if ctx.output.is_json() {
        return format_json(
            &serde_json::json!({ "profile": profile, "response": resp }),
            ctx.output == crate::format::json::OutputMode::JsonCompact,
        );
    }
    Ok(format!(
        "Switched FurrytiesOS performance profile to '{}'.\n",
        ctx.colors.bold(&profile.to_string())
    ))
}

#[derive(Debug, Serialize)]
pub struct HostInfo {
    pub os: String,
    pub version: String,
    pub hostname: String,
    pub kernel: String,
    pub compositor: String,
    pub default_keymap: String,
    pub ipc_socket: String,
    pub socket_exists: bool,
}

pub fn collect_host_info(socket: &Path) -> HostInfo {
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_else(|_| "unknown".into())
        .trim()
        .to_string();
    let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_else(|_| "furryties".into())
        .trim()
        .to_string();
    HostInfo {
        os: "FurrytiesOS".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        hostname,
        kernel,
        compositor: "furryties-compositor (Wayland / Liquid Glass)".into(),
        default_keymap: "ch-fr (Swiss French)".into(),
        ipc_socket: socket.display().to_string(),
        socket_exists: socket.exists(),
    }
}

pub fn cmd_info(ctx: &CommandContext) -> Result<String> {
    let info = collect_host_info(&ctx.socket);
    if ctx.output.is_json() {
        return format_json(&info, ctx.output == crate::format::json::OutputMode::JsonCompact);
    }
    let rows = vec![
        ("OS", format!("{} v{}", info.os, info.version)),
        ("Host", info.hostname),
        ("Kernel", info.kernel),
        ("Compositor", info.compositor),
        ("Keymap", info.default_keymap),
        (
            "IPC Socket",
            format!(
                "{} [{}]",
                info.ipc_socket,
                ctx.colors
                    .status_badge(info.socket_exists, "ONLINE", "OFFLINE")
            ),
        ),
    ];
    Ok(render_kv_table("FurrytiesOS System Information", &rows))
}

#[derive(Debug, Serialize)]
pub struct DoctorCheck {
    pub component: String,
    pub ok: bool,
    pub detail: String,
}

pub async fn cmd_doctor(ctx: &CommandContext) -> Result<String> {
    let mut checks = Vec::new();

    // 1. furrytiesd IPC Ping
    match IpcClient::oneshot(&ctx.socket, Request::Ping, WireFormat::Json, ctx.timeout).await {
        Ok(Response::Pong { uptime_secs }) => checks.push(DoctorCheck {
            component: "furrytiesd IPC".into(),
            ok: true,
            detail: format!("reachable at {} (uptime {}s)", ctx.socket.display(), uptime_secs),
        }),
        Ok(other) => checks.push(DoctorCheck {
            component: "furrytiesd IPC".into(),
            ok: false,
            detail: format!("unexpected ping response: {other:?}"),
        }),
        Err(err) => checks.push(DoctorCheck {
            component: "furrytiesd IPC".into(),
            ok: false,
            detail: format!("unreachable ({err})"),
        }),
    }

    // 2. Wayland session
    let wayland_disp = std::env::var("WAYLAND_DISPLAY").ok();
    checks.push(DoctorCheck {
        component: "Wayland".into(),
        ok: wayland_disp.is_some(),
        detail: wayland_disp
            .map(|d| format!("WAYLAND_DISPLAY={d}"))
            .unwrap_or_else(|| "WAYLAND_DISPLAY not set (TTY/headless mode)".into()),
    });

    // 3. DRM / GPU
    let drm_present = Path::new("/dev/dri").exists();
    checks.push(DoctorCheck {
        component: "DRM / GPU".into(),
        ok: drm_present,
        detail: if drm_present {
            "/dev/dri present".into()
        } else {
            "/dev/dri absent (software fallback)".into()
        },
    });

    // 4. Procfs
    let proc_ok = Path::new("/proc/stat").exists() && Path::new("/proc/meminfo").exists();
    checks.push(DoctorCheck {
        component: "Linux procfs".into(),
        ok: proc_ok,
        detail: if proc_ok {
            "/proc/stat & /proc/meminfo readable".into()
        } else {
            "/proc not mounted".into()
        },
    });

    // 5. Keymap
    let xkb_layout = std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_else(|_| "ch".into());
    let xkb_variant = std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_else(|_| "fr".into());
    checks.push(DoctorCheck {
        component: "XKB Keymap".into(),
        ok: true,
        detail: format!("{xkb_layout}({xkb_variant})"),
    });

    if ctx.output.is_json() {
        return format_json(&checks, ctx.output == crate::format::json::OutputMode::JsonCompact);
    }

    let rows: Vec<Vec<String>> = checks
        .iter()
        .map(|c| {
            vec![
                c.component.clone(),
                ctx.colors.status_badge(c.ok, "PASS", "WARN"),
                c.detail.clone(),
            ]
        })
        .collect();
    Ok(render_grid_table(&["Component", "Status", "Detail"], &rows))
}

/// Generates static shell completion scripts for bash, zsh, or fish.
pub fn generate_completions(shell: ShellKind) -> String {
    let subcommands =
        "status theme glass mode wallpaper audio brightness network bluetooth notify workspaces outputs keymap pkg settings ai info doctor completions";
    match shell {
        ShellKind::Bash => format!(
            "# bash completion for furryties-ctl\n\
             _furryties_ctl_completions() {{\n\
             \tlocal cur=\"${{COMP_WORDS[COMP_CWORD]}}\"\n\
             \tif [[ $COMP_CWORD -eq 1 ]]; then\n\
             \t\tCOMPREPLY=( $(compgen -W \"{subcommands}\" -- \"$cur\") )\n\
             \tfi\n\
             }}\n\
             complete -F _furryties_ctl_completions furryties-ctl\n"
        ),
        ShellKind::Zsh => format!(
            "#compdef furryties-ctl\n\
             _furryties_ctl() {{\n\
             \tlocal -a commands\n\
             \tcommands=(\n\
             \t\t'status:Display system telemetry'\n\
             \t\t'theme:Extract or apply Matugen HCT theme'\n\
             \t\t'glass:Tune Liquid Glass shader uniforms'\n\
             \t\t'mode:Switch performance profile'\n\
             \t\t'wallpaper:Set desktop wallpaper'\n\
             \t\t'audio:Control PipeWire volume/mute'\n\
             \t\t'brightness:Set display brightness'\n\
             \t\t'network:Manage Wi-Fi and networking'\n\
             \t\t'bluetooth:Manage Bluetooth adapter'\n\
             \t\t'notify:Send desktop notification'\n\
             \t\t'workspaces:Inspect or switch workspaces'\n\
             \t\t'outputs:List or scale Wayland outputs'\n\
             \t\t'keymap:Configure XKB layout'\n\
             \t\t'pkg:Query or plan package transactions'\n\
             \t\t'settings:Read or patch settings'\n\
             \t\t'ai:Interact with local furryties-ai'\n\
             \t\t'info:Display host summary'\n\
             \t\t'doctor:Run diagnostics'\n\
             \t\t'completions:Emit shell completions'\n\
             \t)\n\
             \t_describe 'command' commands\n\
             }}\n\
             _furryties_ctl \"$@\"\n"
        ),
        ShellKind::Fish => {
            let mut out = String::from("# fish completion for furryties-ctl\n");
            for cmd in subcommands.split_whitespace() {
                out.push_str(&format!(
                    "complete -c furryties-ctl -f -n '__fish_use_subcommand' -a '{cmd}'\n"
                ));
            }
            out
        }
    }
}
