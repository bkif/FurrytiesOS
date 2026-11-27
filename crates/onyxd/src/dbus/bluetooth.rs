//! BlueZ Bluetooth adapter and device control over D-Bus / `bluetoothctl`.

use onyx_ipc::types::{BluetoothDevice, BluetoothState};
use std::process::Command;
use tracing::warn;

/// Queries the primary BlueZ adapter state and paired devices.
pub async fn query_bluetooth_state() -> BluetoothState {
    let mut state = BluetoothState::default();

    if let Ok(conn) = zbus::Connection::system().await {
        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.bluez",
            "/org/bluez/hci0",
            "org.bluez.Adapter1",
        )
        .await
        {
            if let Ok(powered) = proxy.get_property::<bool>("Powered").await {
                state.powered = powered;
            }
            if let Ok(discovering) = proxy.get_property::<bool>("Discovering").await {
                state.discovering = discovering;
            }
        }
    }

    if let Ok(out) = Command::new("bluetoothctl").args(["devices"]).output() {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            state.devices = parse_bluetoothctl_devices(&stdout);
        }
    }

    state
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluetoothctl_devices() {
        let sample = "Device AA:BB:CC:DD:EE:FF Sony WH-1000XM5\n";
        let devs = parse_bluetoothctl_devices(sample);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].name, "Sony WH-1000XM5");
    }
}
