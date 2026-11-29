//! NetworkManager D-Bus + `nmcli` cache, WPA2/WPA3 profile builder,
//! Wi-Fi scanning, disconnect/forget helpers, and IPv4 address detection.

use furryties_ipc::types::{NetworkState, WifiNetwork};
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use tracing::warn;

/// Supported Wi-Fi security key-management schemes for profile generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Open,
    WpaPsk,
    Wpa3Sae,
    WpaEnterprise,
}

impl WifiSecurity {
    pub fn from_nmcli_str(raw: &str) -> Self {
        let upper = raw.to_ascii_uppercase();
        if upper.contains("SAE") || upper.contains("WPA3") {
            Self::Wpa3Sae
        } else if upper.contains("802.1X") || upper.contains("EAP") {
            Self::WpaEnterprise
        } else if upper.contains("WPA") || upper.contains("WEP") {
            Self::WpaPsk
        } else {
            Self::Open
        }
    }

    pub fn key_mgmt(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::WpaPsk => Some("wpa-psk"),
            Self::Wpa3Sae => Some("sae"),
            Self::WpaEnterprise => Some("wpa-eap"),
        }
    }
}

/// Declarative NetworkManager Wi-Fi connection profile ready for D-Bus or `nmcli`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiConnectionProfile {
    pub id: String,
    pub ssid: String,
    pub security: WifiSecurity,
    pub autoconnect: bool,
    pub hidden: bool,
    pub priority: i32,
    pub properties: BTreeMap<String, String>,
}

impl WifiConnectionProfile {
    pub fn build(ssid: &str, password: Option<&str>, security: WifiSecurity) -> Result<Self, String> {
        let trimmed = ssid.trim();
        if trimmed.is_empty() || trimmed.len() > 32 {
            return Err("SSID must be between 1 and 32 bytes".into());
        }
        let mut properties = BTreeMap::new();
        properties.insert("connection.type".into(), "802-11-wireless".into());
        properties.insert("802-11-wireless.ssid".into(), trimmed.to_string());
        properties.insert("ipv4.method".into(), "auto".into());
        properties.insert("ipv6.method".into(), "auto".into());

        if let Some(km) = security.key_mgmt() {
            properties.insert("802-11-wireless-security.key-mgmt".into(), km.into());
            match password {
                Some(pw) if pw.len() >= 8 && pw.len() <= 63 => {
                    properties.insert("802-11-wireless-security.psk".into(), pw.to_string());
                }
                Some(_) if security == WifiSecurity::WpaEnterprise => {}
                Some(_) => {
                    return Err("WPA2/WPA3 passphrase must be 8..=63 characters".into());
                }
                None if security != WifiSecurity::WpaEnterprise => {
                    return Err("passphrase required for secured Wi-Fi network".into());
                }
                None => {}
            }
        }

        Ok(Self {
            id: format!("furryties-{trimmed}"),
            ssid: trimmed.to_string(),
            security,
            autoconnect: true,
            hidden: false,
            priority: 10,
            properties,
        })
    }

    /// Generates `nmcli` arguments to materialize this connection profile cleanly.
    pub fn to_nmcli_args(&self) -> Vec<String> {
        let mut args = vec![
            "dev".to_string(),
            "wifi".to_string(),
            "connect".to_string(),
            self.ssid.clone(),
        ];
        if let Some(psk) = self.properties.get("802-11-wireless-security.psk") {
            args.push("password".to_string());
            args.push(psk.clone());
        }
        if self.hidden {
            args.push("hidden".to_string());
            args.push("yes".to_string());
        }
        args
    }
}

/// Queries current network state, active Wi-Fi SSID, IPv4 address, and available networks.
pub async fn query_network_state() -> NetworkState {
    let mut state = NetworkState::default();

    if let Ok(Ok(conn)) = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        zbus::Connection::system(),
    )
    .await
    {
        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
        )
        .await
        {
            if let Ok(nm_state) = proxy.get_property::<u32>("State").await {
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
    if let Some(ref ifname) = iface {
        state.ip_address = query_ipv4_address(ifname);
    }
    state.interface = iface;
    state.rx_bytes_s = rx;
    state.tx_bytes_s = tx;
    state
}

/// Connects to a Wi-Fi SSID using validated [`WifiConnectionProfile`] arguments.
pub async fn connect_wifi(ssid: &str, password: Option<&str>) -> anyhow::Result<NetworkState> {
    let sec = if password.is_some() {
        WifiSecurity::WpaPsk
    } else {
        WifiSecurity::Open
    };
    let profile = WifiConnectionProfile::build(ssid, password, sec)
        .map_err(|e| anyhow::anyhow!(e))?;
    let args = profile.to_nmcli_args();

    let out = Command::new("nmcli").args(&args).output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        warn!(ssid, %stderr, "nmcli wifi connect failed");
        anyhow::bail!("failed to connect to '{ssid}': {}", stderr.trim());
    }
    Ok(query_network_state().await)
}

/// Disconnects the currently active Wi-Fi interface.
pub async fn disconnect_wifi() -> anyhow::Result<NetworkState> {
    if let Some(iface) = query_active_wifi_device() {
        let out = Command::new("nmcli")
            .args(["dev", "disconnect", &iface])
            .output()?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            anyhow::bail!("failed to disconnect '{iface}': {}", stderr.trim());
        }
    }
    Ok(query_network_state().await)
}

fn query_active_wifi_device() -> Option<String> {
    let out = Command::new("nmcli")
        .args(["-t", "-f", "DEVICE,TYPE,STATE", "dev"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_active_wifi_device(&stdout)
}

pub fn parse_active_wifi_device(output: &str) -> Option<String> {
    for line in output.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 3 && parts[1] == "wifi" && parts[2] == "connected" {
            return Some(parts[0].to_string());
        }
    }
    None
}

fn query_ipv4_address(iface: &str) -> Option<String> {
    let out = Command::new("nmcli")
        .args(["-g", "IP4.ADDRESS", "dev", "show", iface])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|s| s.split('/').next().unwrap_or(s).to_string())
}

fn scan_wifi_nmcli() -> Option<Vec<WifiNetwork>> {
    let out = Command::new("nmcli")
        .args([
            "-t",
            "-f",
            "ACTIVE,SSID,SIGNAL,SECURITY",
            "dev",
            "wifi",
            "list",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    Some(parse_nmcli_wifi(&stdout))
}

/// Parses terse `nmcli` Wi-Fi scan lines, handling escaped colons (`\:`),
/// deduplicating repeated BSSIDs by strongest signal, and sorting active-first.
pub fn parse_nmcli_wifi(output: &str) -> Vec<WifiNetwork> {
    let mut by_ssid: BTreeMap<String, WifiNetwork> = BTreeMap::new();
    for line in output.lines() {
        let parts = split_nmcli_escaped(line);
        if parts.len() < 4 {
            continue;
        }
        let ssid = parts[1].trim();
        if ssid.is_empty() {
            continue;
        }
        let candidate = WifiNetwork {
            active: parts[0] == "yes",
            ssid: ssid.to_string(),
            signal_strength: parts[2].trim().parse().unwrap_or(0),
            secured: !parts[3].trim().is_empty() && parts[3].trim() != "--",
        };
        by_ssid
            .entry(candidate.ssid.clone())
            .and_modify(|existing| {
                if candidate.active || candidate.signal_strength > existing.signal_strength {
                    existing.active |= candidate.active;
                    existing.signal_strength = existing.signal_strength.max(candidate.signal_strength);
                    existing.secured |= candidate.secured;
                }
            })
            .or_insert(candidate);
    }

    let mut nets: Vec<WifiNetwork> = by_ssid.into_values().collect();
    nets.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.signal_strength.cmp(&a.signal_strength))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    nets
}

fn split_nmcli_escaped(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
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
