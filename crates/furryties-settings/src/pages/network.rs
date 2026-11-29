//! NetworkManager, DNS-over-TLS, VPN, and nftables Firewall UI page.

use crate::schema::NetworkSettings;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_network_page(network: &NetworkSettings, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let servers = network.dns_provider.servers();
    let dns_summary = if servers.is_empty() {
        if network.custom_dns_servers.is_empty() {
            "DHCP automatic".to_string()
        } else {
            network.custom_dns_servers.join(", ")
        }
    } else {
        servers.join(", ")
    };

    vec![
        Widget::new(
            4001,
            WidgetKind::Label {
                text: "Network, Encrypted DNS & Firewall".into(),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            4002,
            WidgetKind::Toggle {
                checked: network.wifi_enabled,
                label: "Wi-Fi Radio Enabled".into(),
                action_id: "settings.network.wifi".into(),
            },
        ),
        Widget::new(
            4003,
            WidgetKind::Toggle {
                checked: network.airplane_mode,
                label: "Airplane Mode (kill Wi-Fi & Bluetooth RF)".into(),
                action_id: "settings.network.airplane_mode".into(),
            },
        ),
        Widget::new(
            4004,
            WidgetKind::Toggle {
                checked: network.randomize_wifi_mac,
                label: "Randomize Wi-Fi MAC Address per SSID".into(),
                action_id: "settings.network.randomize_mac".into(),
            },
        ),
        Widget::new(
            4005,
            WidgetKind::Toggle {
                checked: network.firewall_enabled,
                label: "nftables Stateful Firewall (default-deny inbound)".into(),
                action_id: "settings.network.firewall".into(),
            },
        ),
        Widget::new(
            4010,
            WidgetKind::Label {
                text: format!(
                    "DNS Resolver: {}  •  Endpoints: {}",
                    network.dns_provider.as_str(),
                    dns_summary
                ),
                font_size: 12.5,
                color: primary,
            },
        ),
        Widget::new(
            4011,
            WidgetKind::Label {
                text: format!(
                    "Active VPN: {}  •  IPv6 Privacy Extensions: {}",
                    network.active_vpn_profile.as_deref().unwrap_or("Disconnected"),
                    if network.ipv6_privacy_extensions { "Enabled" } else { "Disabled" }
                ),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            4012,
            WidgetKind::Button {
                label: "Switch to Quad9 DNS-over-TLS".into(),
                action_id: "settings.network.dns.quad9".into(),
                radii: CornerRadii::PILL,
            },
        ),
    ]
}
