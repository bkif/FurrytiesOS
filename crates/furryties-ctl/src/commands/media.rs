//! PipeWire audio, backlight brightness, NetworkManager Wi-Fi, and BlueZ Bluetooth commands.

use crate::cli::{AudioCommand, BluetoothCommand, NetworkCommand};
use crate::commands::CommandContext;
use crate::format::json::{format_json, OutputMode};
use crate::format::table::render_grid_table;
use anyhow::{Context, Result};
use furryties_ipc::client::IpcClient;
use furryties_ipc::protocol::{Request, Response, WireFormat};
use furryties_ipc::types::AudioTarget;

pub async fn cmd_audio(ctx: &CommandContext, action: AudioCommand) -> Result<String> {
    let (target, level, muted) = match action {
        AudioCommand::Set {
            percent,
            source,
            muted,
        } => (
            if source {
                AudioTarget::DefaultSource
            } else {
                AudioTarget::DefaultSink
            },
            (percent / 100.0).clamp(0.0, 1.5),
            muted,
        ),
        AudioCommand::Mute { source } => (
            if source {
                AudioTarget::DefaultSource
            } else {
                AudioTarget::DefaultSink
            },
            1.0,
            true,
        ),
        AudioCommand::Unmute { source } => (
            if source {
                AudioTarget::DefaultSource
            } else {
                AudioTarget::DefaultSink
            },
            1.0,
            false,
        ),
    };

    let resp = IpcClient::oneshot(
        &ctx.socket,
        Request::SetVolume {
            target,
            level,
            muted,
        },
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to update PipeWire audio state")?;

    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    match resp {
        Response::Audio(a) => Ok(format!(
            "Audio updated: sink={} {:.0}%{} | source={} {:.0}%{}\n",
            a.sink_name,
            a.sink_volume * 100.0,
            if a.sink_muted { " [MUTED]" } else { "" },
            a.source_name,
            a.source_volume * 100.0,
            if a.source_muted { " [MUTED]" } else { "" }
        )),
        _ => Ok(format!(
            "Audio updated ({target:?} level={:.0}% muted={muted}).\n",
            level * 100.0
        )),
    }
}

pub async fn cmd_brightness(ctx: &CommandContext, percent: f32) -> Result<String> {
    let level = (percent / 100.0).clamp(0.0, 1.0);
    let resp = IpcClient::oneshot(
        &ctx.socket,
        Request::SetBrightness { level },
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to update brightness")?;
    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    Ok(format!("Display brightness set to {:.0}%.\n", level * 100.0))
}

pub async fn cmd_network(ctx: &CommandContext, action: NetworkCommand) -> Result<String> {
    let req = match action {
        NetworkCommand::Scan => Request::ScanWifi,
        NetworkCommand::Connect { ssid, password } => Request::ConnectWifi { ssid, password },
        NetworkCommand::Disconnect => Request::DisconnectWifi,
    };
    let resp = IpcClient::oneshot(&ctx.socket, req, WireFormat::Json, ctx.timeout)
        .await
        .context("failed to execute network command")?;
    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    if let Response::Network(net) = resp {
        if !net.available_wifi.is_empty() {
            let rows: Vec<Vec<String>> = net
                .available_wifi
                .iter()
                .map(|ap| {
                    vec![
                        if ap.active {
                            format!("* {}", ap.ssid)
                        } else {
                            format!("  {}", ap.ssid)
                        },
                        format!("{}%", ap.signal_strength),
                        if ap.secured { "WPA/SAE" } else { "Open" }.into(),
                    ]
                })
                .collect();
            return Ok(render_grid_table(&["SSID", "Signal", "Security"], &rows));
        }
        return Ok(format!(
            "Network: connected={} ssid={}\n",
            net.connected,
            net.active_ssid.as_deref().unwrap_or("none")
        ));
    }
    Ok("Network command completed.\n".into())
}

pub async fn cmd_bluetooth(ctx: &CommandContext, action: BluetoothCommand) -> Result<String> {
    let req = match action {
        BluetoothCommand::Power { state } => Request::SetBluetoothPower {
            powered: state == "on",
        },
        BluetoothCommand::Connect { address } => Request::ConnectBluetooth { address },
    };
    let resp = IpcClient::oneshot(&ctx.socket, req, WireFormat::Json, ctx.timeout)
        .await
        .context("failed to execute bluetooth command")?;
    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    if let Response::Bluetooth(bt) = resp {
        let rows: Vec<Vec<String>> = bt
            .devices
            .iter()
            .map(|d| {
                vec![
                    d.address.clone(),
                    d.name.clone(),
                    if d.connected { "Connected" } else if d.paired { "Paired" } else { "Discovered" }.into(),
                    d.battery_percent
                        .map(|b| format!("{b}%"))
                        .unwrap_or_else(|| "—".into()),
                ]
            })
            .collect();
        if rows.is_empty() {
            return Ok(format!("Bluetooth powered={}.\n", bt.powered));
        }
        return Ok(render_grid_table(
            &["Address", "Name", "State", "Battery"],
            &rows,
        ));
    }
    Ok("Bluetooth command completed.\n".into())
}
