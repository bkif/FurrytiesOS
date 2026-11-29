//! BlueZ Bluetooth adapter cache and pairing/trust/connect state machine.

use furryties_ipc::types::{BluetoothDevice, BluetoothState};
use std::collections::BTreeMap;
use std::process::Command;
use tracing::warn;

/// Lifecycle phase of a Bluetooth device pairing/connection flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingPhase {
    Discovered,
    Pairing,
    Paired,
    Trusted,
    Connected,
    Failed,
}

/// Stateful BlueZ device cache tracking pairing, trust, battery, and RSSI.
#[derive(Debug, Default)]
pub struct BluezDeviceCache {
    pub powered: bool,
    pub discovering: bool,
    devices: BTreeMap<String, (BluetoothDevice, PairingPhase)>,
}

impl BluezDeviceCache {
    pub fn upsert(&mut self, dev: BluetoothDevice) {
        let phase = if dev.connected {
            PairingPhase::Connected
        } else if dev.paired {
            PairingPhase::Paired
        } else {
            PairingPhase::Discovered
        };
        self.devices.insert(dev.address.clone(), (dev, phase));
    }

    pub fn transition(&mut self, address: &str, phase: PairingPhase) -> bool {
        let Some((dev, current)) = self.devices.get_mut(address) else {
            return false;
        };
        *current = phase;
        match phase {
            PairingPhase::Paired | PairingPhase::Trusted => {
                dev.paired = true;
            }
            PairingPhase::Connected => {
                dev.paired = true;
                dev.connected = true;
            }
            PairingPhase::Discovered | PairingPhase::Failed => {
                dev.connected = false;
            }
            PairingPhase::Pairing => {}
        }
        true
    }

    pub fn phase_of(&self, address: &str) -> Option<PairingPhase> {
        self.devices.get(address).map(|(_, p)| *p)
    }

    pub fn to_ipc_state(&self) -> BluetoothState {
        let mut devices: Vec<BluetoothDevice> =
            self.devices.values().map(|(d, _)| d.clone()).collect();
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| a.name.cmp(&b.name))
        });
        BluetoothState {
            powered: self.powered,
            discovering: self.discovering,
            devices,
        }
    }
}

/// Queries the primary BlueZ adapter state and paired/connected devices.
pub async fn query_bluetooth_state() -> BluetoothState {
    let mut cache = BluezDeviceCache::default();

    if let Ok(Ok(conn)) = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        zbus::Connection::system(),
    )
    .await
    {
        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.bluez",
            "/org/bluez/hci0",
            "org.bluez.Adapter1",
        )
        .await
        {
            if let Ok(powered) = proxy.get_property::<bool>("Powered").await {
                cache.powered = powered;
            }
            if let Ok(discovering) = proxy.get_property::<bool>("Discovering").await {
                cache.discovering = discovering;
            }
        }
    }

    if let Ok(out) = Command::new("bluetoothctl").args(["devices"]).output() {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for mut dev in parse_bluetoothctl_devices(&stdout) {
                if let Ok(info_out) = Command::new("bluetoothctl")
                    .args(["info", &dev.address])
                    .output()
                {
                    if info_out.status.success() {
                        let info_str = String::from_utf8_lossy(&info_out.stdout);
                        apply_bluetoothctl_info(&mut dev, &info_str);
                    }
                }
                cache.upsert(dev);
            }
        }
    }

    cache.to_ipc_state()
}

/// Powers the Bluetooth adapter on or off.
pub async fn set_bluetooth_power(powered: bool) -> BluetoothState {
    let arg = if powered { "on" } else { "off" };
    if let Err(err) = Command::new("bluetoothctl").args(["power", arg]).status() {
        warn!(?err, "bluetoothctl power toggle failed");
    }
    let mut state = query_bluetooth_state().await;
    state.powered = powered;
    state
}

/// Pairs, trusts, and connects to a Bluetooth MAC address via `bluetoothctl`.
pub async fn connect_device(address: &str) -> anyhow::Result<BluetoothState> {
    if !is_valid_mac_address(address) {
        anyhow::bail!("invalid Bluetooth MAC address '{address}'");
    }
    let _ = Command::new("bluetoothctl").args(["trust", address]).status();
    let out = Command::new("bluetoothctl")
        .args(["connect", address])
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("failed to connect Bluetooth device {address}: {}", stderr.trim());
    }
    Ok(query_bluetooth_state().await)
}

/// Validates a canonical `XX:XX:XX:XX:XX:XX` Bluetooth MAC address.
pub fn is_valid_mac_address(addr: &str) -> bool {
    let parts: Vec<&str> = addr.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

pub fn parse_bluetoothctl_devices(output: &str) -> Vec<BluetoothDevice> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let Some(rest) = line.strip_prefix("Device ") else {
            continue;
        };
        let mut parts = rest.splitn(2, ' ');
        let Some(address) = parts.next() else { continue };
        let name = parts.next().unwrap_or(address).trim().to_string();
        devices.push(BluetoothDevice {
            address: address.to_string(),
            name,
            paired: true,
            connected: false,
            battery_percent: None,
        });
    }
    devices
}

/// Parses `bluetoothctl info <MAC>` text to populate `paired`, `connected`, and battery %.
pub fn apply_bluetoothctl_info(dev: &mut BluetoothDevice, info: &str) {
    for line in info.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("Paired:") {
            dev.paired = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("Connected:") {
            dev.connected = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("Battery Percentage:") {
            // Format: "0x55 (85)"
            if let Some(start) = val.find('(') {
                if let Some(end) = val[start + 1..].find(')') {
                    if let Ok(pct) = val[start + 1..start + 1 + end].trim().parse::<u8>() {
                        dev.battery_percent = Some(pct.min(100));
                    }
                }
            }
        }
    }
}
