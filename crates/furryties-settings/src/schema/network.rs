//! NetworkManager, DNS-over-TLS, nftables firewall, VPN, and Bluetooth settings schema.

use furryties_ipc::app_types::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// DNS privacy & resolver preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DnsProvider {
    #[default]
    AutomaticDhcp,
    Quad9Dot,
    CloudflareDot,
    MullvadDot,
    Custom,
}

impl DnsProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutomaticDhcp => "automatic-dhcp",
            Self::Quad9Dot => "quad9-dot",
            Self::CloudflareDot => "cloudflare-dot",
            Self::MullvadDot => "mullvad-dot",
            Self::Custom => "custom",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "quad9" | "quad9-dot" => Self::Quad9Dot,
            "cloudflare" | "cloudflare-dot" => Self::CloudflareDot,
            "mullvad" | "mullvad-dot" => Self::MullvadDot,
            "custom" => Self::Custom,
            _ => Self::AutomaticDhcp,
        }
    }

    pub fn servers(self) -> &'static [&'static str] {
        match self {
            Self::AutomaticDhcp => &[],
            Self::Quad9Dot => &["9.9.9.9#dns.quad9.net", "149.112.112.112#dns.quad9.net"],
            Self::CloudflareDot => &["1.1.1.1#cloudflare-dns.com", "1.0.0.1#cloudflare-dns.com"],
            Self::MullvadDot => &["194.242.2.2#dns.mullvad.net"],
            Self::Custom => &[],
        }
    }
}

/// Preferred Bluetooth A2DP audio codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BluetoothAudioCodec {
    #[default]
    Ldac,
    AptxHd,
    Aac,
    SbcXq,
}

impl BluetoothAudioCodec {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ldac => "ldac",
            Self::AptxHd => "aptx-hd",
            Self::Aac => "aac",
            Self::SbcXq => "sbc-xq",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "aptx-hd" | "aptx" => Self::AptxHd,
            "aac" => Self::Aac,
            "sbc-xq" | "sbc" => Self::SbcXq,
            _ => Self::Ldac,
        }
    }
}

/// Complete Network & Bluetooth settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub wifi_enabled: bool,
    pub airplane_mode: bool,
    pub randomize_wifi_mac: bool,
    pub ipv6_privacy_extensions: bool,
    pub dns_provider: DnsProvider,
    pub custom_dns_servers: Vec<String>,
    pub firewall_enabled: bool,
    pub firewall_allow_lan_mdns: bool,
    pub active_vpn_profile: Option<String>,
    pub bluetooth_enabled: bool,
    pub bluetooth_discoverable: bool,
    pub bluetooth_auto_connect_audio: bool,
    pub bluetooth_codec: BluetoothAudioCodec,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            airplane_mode: false,
            randomize_wifi_mac: true,
            ipv6_privacy_extensions: true,
            dns_provider: DnsProvider::Quad9Dot,
            custom_dns_servers: Vec::new(),
            firewall_enabled: true,
            firewall_allow_lan_mdns: true,
            active_vpn_profile: None,
            bluetooth_enabled: true,
            bluetooth_discoverable: false,
            bluetooth_auto_connect_audio: true,
            bluetooth_codec: BluetoothAudioCodec::Ldac,
        }
    }
}

impl NetworkSettings {
    pub fn sanitize(&mut self) {
        if self.airplane_mode {
            self.wifi_enabled = false;
            self.bluetooth_enabled = false;
            self.bluetooth_discoverable = false;
        }
        self.custom_dns_servers.retain(|s| !s.trim().is_empty());
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert("wifi_enabled".into(), SettingValue::Bool(self.wifi_enabled));
        m.insert("airplane_mode".into(), SettingValue::Bool(self.airplane_mode));
        m.insert(
            "randomize_wifi_mac".into(),
            SettingValue::Bool(self.randomize_wifi_mac),
        );
        m.insert(
            "dns_provider".into(),
            SettingValue::Text(self.dns_provider.as_str().into()),
        );
        m.insert(
            "firewall_enabled".into(),
            SettingValue::Bool(self.firewall_enabled),
        );
        m.insert(
            "bluetooth_enabled".into(),
            SettingValue::Bool(self.bluetooth_enabled),
        );
        m.insert(
            "bluetooth_discoverable".into(),
            SettingValue::Bool(self.bluetooth_discoverable),
        );
        m.insert(
            "bluetooth_codec".into(),
            SettingValue::Text(self.bluetooth_codec.as_str().into()),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("wifi_enabled", SettingValue::Bool(b)) => self.wifi_enabled = *b,
                ("airplane_mode", SettingValue::Bool(b)) => self.airplane_mode = *b,
                ("randomize_wifi_mac", SettingValue::Bool(b)) => self.randomize_wifi_mac = *b,
                ("dns_provider", SettingValue::Text(s)) => {
                    self.dns_provider = DnsProvider::from_str_lossy(s);
                }
                ("firewall_enabled", SettingValue::Bool(b)) => self.firewall_enabled = *b,
                ("bluetooth_enabled", SettingValue::Bool(b)) => self.bluetooth_enabled = *b,
                ("bluetooth_discoverable", SettingValue::Bool(b)) => {
                    self.bluetooth_discoverable = *b;
                }
                ("bluetooth_codec", SettingValue::Text(s)) => {
                    self.bluetooth_codec = BluetoothAudioCodec::from_str_lossy(s);
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}
