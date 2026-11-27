//! NetworkManager integration (D-Bus + `nmcli` fallback) for Wi-Fi scanning,
//! connection management, and live interface throughput telemetry.

use onyx_ipc::types::{NetworkState, WifiNetwork};
use std::fs;
use std::process::Command;
use tracing::warn;

/// Queries current network state, active Wi-Fi SSID, and available networks.
pub async fn query_network_state() -> NetworkState {
    let mut state = NetworkState::default();

    // Check D-Bus system bus availability for NetworkManager.
    if let Ok(conn) = zbus::Connection::system().await {
        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
        )
        .await
        {
            if let Ok(nm_state) = proxy.get_property::<u32>("State").await {
                // NM_STATE_CONNECTED_GLOBAL = 70, LOCAL = 50, SITE = 60
                state.connected = nm_state >= 50;
            }
        }
    }

    if let Some(wifi) = scan_wifi_nmcli() {
        if let Some(active) = wifi.iter().find(|w| w.active) {
            state.connected = true;
            state.active_ssid = Some(active.ssid.clone());
        }
        state.available_wifi = wifi;
    }

    let (iface, rx, tx) = read_net_dev_counters();
    state.interface = iface;
    state.rx_bytes_s = rx;
    state.tx_bytes_s = tx;
    state
}

/// Connects to a Wi-Fi SSID using `nmcli`.
pub async fn connect_wifi(ssid: &str, password: Option<&str>) -> anyhow::Result<NetworkState> {
    let mut cmd = Command::new("nmcli");
    cmd.args(["dev", "wifi", "connect", ssid]);
    if let Some(pw) = password {
        cmd.args(["password", pw]);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        warn!(ssid, %stderr, "nmcli wifi connect failed");
        anyhow::bail!("failed to connect to '{ssid}': {}", stderr.trim());
    }
    Ok(query_network_state().await)
}

fn scan_wifi_nmcli() -> Option<Vec<WifiNetwork>> {
    let out = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    Some(parse_nmcli_wifi(&stdout))
}

pub fn parse_nmcli_wifi(output: &str) -> Vec<WifiNetwork> {
    let mut nets = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 4 {
            continue;
        }
        let ssid = parts[1].trim();
        if ssid.is_empty() {
            continue;
        }
        nets.push(WifiNetwork {
            active: parts[0] == "yes",
            ssid: ssid.to_string(),
            signal_strength: parts[2].parse().unwrap_or(0),
            secured: !parts[3].trim().is_empty() && parts[3].trim() != "--",
        });
    }
    nets
}

fn read_net_dev_counters() -> (Option<String>, u64, u64) {
    let Ok(raw) = fs::read_to_string("/proc/net/dev") else {
        return (None, 0, 0);
    };
    for line in raw.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface == "lo" {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if cols.len() >= 9 {
            return (Some(iface.to_string()), cols[0], cols[8]);
        }
    }
    (None, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nmcli_output() {
        let raw = "yes:OnyxLab-5G:88:WPA2\nno:GuestWiFi:54:--\n";
        let nets = parse_nmcli_wifi(raw);
        assert_eq!(nets.len(), 2);
        assert!(nets[0].active);
        assert!(nets[0].secured);
        assert!(!nets[1].secured);
    }
}
