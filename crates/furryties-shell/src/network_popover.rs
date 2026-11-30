//! Interactive TopBar Wi-Fi & Bluetooth quick-connect popover for `furryties-shell`.
//!
//! Displays ranked Wi-Fi access points with signal-strength bars, handles WPA
//! passphrase entry and validation for secured networks, manages Bluetooth adapter
//! power & pairing state, and emits strongly-typed `furrytiesd` IPC [`Request`]s.

use furryties_ipc::protocol::Request;
use furryties_ipc::types::{BluetoothDevice, BluetoothState, NetworkState, WifiNetwork};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Active tab inside [`NetworkPopover`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConnectivityTab {
    #[default]
    Wifi,
    Bluetooth,
}

/// Per-device Bluetooth pairing/connection UX state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BluetoothDevicePhase {
    Available,
    Pairing,
    Paired,
    Connecting,
    Connected,
}

/// View model for a Wi-Fi SSID row inside the popover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiListItem {
    pub ssid: String,
    pub signal_strength: u8,
    pub signal_bars: u8,
    pub secured: bool,
    pub active: bool,
    pub saved: bool,
}

/// View model for a Bluetooth device row inside the popover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothListItem {
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    pub battery_percent: Option<u8>,
    pub phase: BluetoothDevicePhase,
}

/// Stateful TopBar Wi-Fi & Bluetooth quick-connect popover.
#[derive(Debug, Clone, Default)]
pub struct NetworkPopover {
    pub visible: bool,
    pub active_tab: ConnectivityTab,
    pub scanning_wifi: bool,
    pub wifi_connected: bool,
    pub active_ssid: Option<String>,
    pub ip_address: Option<String>,
    pub saved_ssids: HashSet<String>,
    pub wifi_items: Vec<WifiListItem>,
    pub password_prompt_ssid: Option<String>,
    pub password_buffer: String,
    pub bluetooth_powered: bool,
    pub bluetooth_discovering: bool,
    pub bluetooth_items: Vec<BluetoothListItem>,
    bt_phases: HashMap<String, BluetoothDevicePhase>,
}

impl NetworkPopover {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, tab: ConnectivityTab) {
        self.visible = true;
        self.active_tab = tab;
    }

    pub fn close(&mut self) {
        self.visible = false;
        self.cancel_password_prompt();
    }

    pub fn switch_tab(&mut self, tab: ConnectivityTab) {
        self.active_tab = tab;
        if tab != ConnectivityTab::Wifi {
            self.cancel_password_prompt();
        }
    }

    /// Marks an SSID as saved (e.g. from NetworkManager profile cache).
    pub fn mark_ssid_saved(&mut self, ssid: impl Into<String>) {
        self.saved_ssids.insert(ssid.into());
        for item in &mut self.wifi_items {
            if self.saved_ssids.contains(&item.ssid) {
                item.saved = true;
            }
        }
    }

    /// Synchronizes Wi-Fi state from `furrytiesd`'s [`NetworkState`].
    pub fn sync_network(&mut self, state: &NetworkState) {
        self.scanning_wifi = false;
        self.wifi_connected = state.connected;
        self.active_ssid = state.active_ssid.clone();
        self.ip_address = state.ip_address.clone();
        if let Some(ref ssid) = state.active_ssid {
            self.saved_ssids.insert(ssid.clone());
        }

        let mut items: Vec<WifiListItem> = state
            .available_wifi
            .iter()
            .map(|n| self.to_wifi_item(n))
            .collect();
        items.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| b.saved.cmp(&a.saved))
                .then_with(|| b.signal_strength.cmp(&a.signal_strength))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        self.wifi_items = items;
    }

    /// Synchronizes Bluetooth state from `furrytiesd`'s [`BluetoothState`].
    pub fn sync_bluetooth(&mut self, state: &BluetoothState) {
        self.bluetooth_powered = state.powered;
        self.bluetooth_discovering = state.discovering;

        let mut items: Vec<BluetoothListItem> = state
            .devices
            .iter()
            .map(|dev| self.to_bt_item(dev))
            .collect();
        items.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| a.name.cmp(&b.name))
        });
        self.bluetooth_items = items;
    }

    /// Triggers a live Wi-Fi scan over IPC.
    pub fn trigger_wifi_scan(&mut self) -> Request {
        self.scanning_wifi = true;
        Request::ScanWifi
    }

    /// Initiates connection to a Wi-Fi SSID. Secured unsaved networks open the password prompt
    /// first (`None`); open or saved networks immediately emit [`Request::ConnectWifi`].
    pub fn select_wifi_network(&mut self, ssid: &str) -> Option<Request> {
        let entry = self.wifi_items.iter().find(|n| n.ssid == ssid)?;
        if entry.active {
            return Some(Request::DisconnectWifi);
        }
        if entry.secured && !entry.saved {
            self.password_prompt_ssid = Some(ssid.to_string());
            self.password_buffer.clear();
            return None;
        }
        Some(Request::ConnectWifi {
            ssid: ssid.to_string(),
            password: None,
        })
    }

    /// Appends a typed character to the WPA passphrase prompt buffer.
    pub fn push_password_char(&mut self, ch: char) {
        if self.password_prompt_ssid.is_some() && !ch.is_control() && self.password_buffer.len() < 63
        {
            self.password_buffer.push(ch);
        }
    }

    pub fn backspace_password(&mut self) {
        self.password_buffer.pop();
    }

    pub fn cancel_password_prompt(&mut self) {
        self.password_prompt_ssid = None;
        self.password_buffer.clear();
    }

    /// Validates the entered WPA2/WPA3 passphrase (`8..=63` chars) and emits [`Request::ConnectWifi`].
    pub fn submit_wifi_password(&mut self) -> Result<Request, String> {
        let ssid = self
            .password_prompt_ssid
            .clone()
            .ok_or_else(|| "no Wi-Fi password prompt is active".to_string())?;
        let pass = self.password_buffer.trim().to_string();
        if pass.len() < 8 {
            return Err("WPA passphrase must be at least 8 characters".to_string());
        }
        self.saved_ssids.insert(ssid.clone());
        self.cancel_password_prompt();
        Ok(Request::ConnectWifi {
            ssid,
            password: Some(pass),
        })
    }

    /// Toggles Bluetooth adapter power and emits [`Request::SetBluetoothPower`].
    pub fn toggle_bluetooth_power(&mut self) -> Request {
        let next = !self.bluetooth_powered;
        self.bluetooth_powered = next;
        if !next {
            self.bt_phases.clear();
        }
        Request::SetBluetoothPower { powered: next }
    }

    /// Initiates pairing or connection to a Bluetooth device by MAC address.
    pub fn select_bluetooth_device(&mut self, address: &str) -> Option<Request> {
        if !self.bluetooth_powered {
            return None;
        }
        let dev = self.bluetooth_items.iter_mut().find(|d| d.address == address)?;
        let next_phase = if dev.paired {
            BluetoothDevicePhase::Connecting
        } else {
            BluetoothDevicePhase::Pairing
        };
        dev.phase = next_phase;
        self.bt_phases.insert(address.to_string(), next_phase);
        Some(Request::ConnectBluetooth {
            address: address.to_string(),
        })
    }

    fn to_wifi_item(&self, net: &WifiNetwork) -> WifiListItem {
        WifiListItem {
            ssid: net.ssid.clone(),
            signal_strength: net.signal_strength,
            signal_bars: signal_strength_to_bars(net.signal_strength),
            secured: net.secured,
            active: net.active,
            saved: net.active || self.saved_ssids.contains(&net.ssid),
        }
    }

    fn to_bt_item(&self, dev: &BluetoothDevice) -> BluetoothListItem {
        let phase = if dev.connected {
            BluetoothDevicePhase::Connected
        } else if let Some(&pending) = self.bt_phases.get(&dev.address) {
            pending
        } else if dev.paired {
            BluetoothDevicePhase::Paired
        } else {
            BluetoothDevicePhase::Available
        };

        BluetoothListItem {
            address: dev.address.clone(),
            name: dev.name.clone(),
            paired: dev.paired,
            connected: dev.connected,
            battery_percent: dev.battery_percent,
            phase,
        }
    }
}

/// Maps `0..=100` Wi-Fi signal percentage to `0..=4` icon bars.
pub fn signal_strength_to_bars(strength: u8) -> u8 {
    match strength {
        0..=10 => 0,
        11..=35 => 1,
        36..=60 => 2,
        61..=82 => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_ranking_password_prompt_and_ipc_connect_work() {
        let mut pop = NetworkPopover::new();
        pop.open(ConnectivityTab::Wifi);
        pop.sync_network(&NetworkState {
            connected: true,
            active_ssid: Some("FurrytiesLab".into()),
            ip_address: Some("10.0.0.12".into()),
            interface: Some("wlan0".into()),
            rx_bytes_s: 0,
            tx_bytes_s: 0,
            available_wifi: vec![
                WifiNetwork {
                    ssid: "CafeGuest".into(),
                    signal_strength: 78,
                    secured: false,
                    active: false,
                },
                WifiNetwork {
                    ssid: "SecureOffice".into(),
                    signal_strength: 92,
                    secured: true,
                    active: false,
                },
                WifiNetwork {
                    ssid: "FurrytiesLab".into(),
                    signal_strength: 65,
                    secured: true,
                    active: true,
                },
            ],
        });

        assert_eq!(pop.wifi_items[0].ssid, "FurrytiesLab");
        assert_eq!(pop.wifi_items[1].ssid, "SecureOffice");
        assert_eq!(pop.wifi_items[1].signal_bars, 4);

        assert!(pop.select_wifi_network("SecureOffice").is_none());
        assert_eq!(pop.password_prompt_ssid.as_deref(), Some("SecureOffice"));

        for ch in "short".chars() {
            pop.push_password_char(ch);
        }
        assert!(pop.submit_wifi_password().is_err());

        for ch in "-pass123".chars() {
            pop.push_password_char(ch);
        }
        let req = pop.submit_wifi_password().unwrap();
        assert_eq!(
            req,
            Request::ConnectWifi {
                ssid: "SecureOffice".into(),
                password: Some("short-pass123".into()),
            }
        );
        assert!(pop.password_prompt_ssid.is_none());
    }

    #[test]
    fn bluetooth_power_and_pairing_transitions_emit_requests() {
        let mut pop = NetworkPopover::new();
        pop.sync_bluetooth(&BluetoothState {
            powered: false,
            discovering: false,
            devices: vec![BluetoothDevice {
                address: "AA:BB:CC:DD:EE:FF".into(),
                name: "Keychron K2".into(),
                paired: false,
                connected: false,
                battery_percent: Some(85),
            }],
        });

        assert!(pop.select_bluetooth_device("AA:BB:CC:DD:EE:FF").is_none());

        assert_eq!(
            pop.toggle_bluetooth_power(),
            Request::SetBluetoothPower { powered: true }
        );
        let req = pop.select_bluetooth_device("AA:BB:CC:DD:EE:FF").unwrap();
        assert_eq!(
            req,
            Request::ConnectBluetooth {
                address: "AA:BB:CC:DD:EE:FF".into(),
            }
        );
        assert_eq!(pop.bluetooth_items[0].phase, BluetoothDevicePhase::Pairing);
    }
}
