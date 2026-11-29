//! Storage I/O and Network interface throughput dashboard view.

use crate::history::{TelemetryHistory, TimeResolution};
use crate::sensors::NetInterfaceRate;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Builds the Storage & Network telemetry panel.
pub fn build_storage_net_panel(
    history: &TelemetryHistory,
    interfaces: &[NetInterfaceRate],
    res: TimeResolution,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let secondary = ColorRGBA::from_hex(&theme.secondary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let disk_r = history.disk_read_mbs.stats(res);
    let disk_w = history.disk_write_mbs.stats(res);
    let net_rx = history.net_rx_mbs.stats(res);
    let net_tx = history.net_tx_mbs.stats(res);

    // Storage Card
    let mut disk_children = vec![
        Widget::new(
            4001,
            WidgetKind::Label {
                text: format!(
                    "Block Storage I/O  •  Read {:.2} MiB/s (p95 {:.2})  •  Write {:.2} MiB/s (p95 {:.2})",
                    disk_r.latest, disk_r.p95, disk_w.latest, disk_w.p95
                ),
                font_size: 14.0,
                color: on_surface,
            },
        ),
        Widget::new(
            4002,
            WidgetKind::Sparkline {
                samples: history
                    .disk_read_mbs
                    .as_normalized_vec(res, disk_r.max.max(50.0)),
                color: primary,
            },
        ),
        Widget::new(
            4003,
            WidgetKind::Sparkline {
                samples: history
                    .disk_write_mbs
                    .as_normalized_vec(res, disk_w.max.max(50.0)),
                color: secondary,
            },
        ),
    ];

    if let Some(ref report) = history.latest_disk {
        if report.devices.is_empty() {
            disk_children.push(Widget::new(
                4010,
                WidgetKind::Label {
                    text: "No physical block devices detected in /proc/diskstats.".into(),
                    font_size: 12.0,
                    color: muted,
                },
            ));
        } else {
            for (idx, dev) in report.devices.iter().take(8).enumerate() {
                disk_children.push(Widget::new(
                    4010 + idx as u64,
                    WidgetKind::Label {
                        text: format!(
                            "  {:12}  R {:>8.1} KiB/s  •  W {:>8.1} KiB/s  •  Queue: {}",
                            dev.device, dev.read_kib_s, dev.write_kib_s, dev.in_flight_ios
                        ),
                        font_size: 12.0,
                        color: muted,
                    },
                ));
            }
        }
    }

    // Network Card
    let mut net_children = vec![
        Widget::new(
            4101,
            WidgetKind::Label {
                text: format!(
                    "Network Throughput  •  RX {:.2} MiB/s (max {:.2})  •  TX {:.2} MiB/s (max {:.2})",
                    net_rx.latest, net_rx.max, net_tx.latest, net_tx.max
                ),
                font_size: 14.0,
                color: on_surface,
            },
        ),
        Widget::new(
            4102,
            WidgetKind::Sparkline {
                samples: history
                    .net_rx_mbs
                    .as_normalized_vec(res, net_rx.max.max(10.0)),
                color: primary,
            },
        ),
        Widget::new(
            4103,
            WidgetKind::Sparkline {
                samples: history
                    .net_tx_mbs
                    .as_normalized_vec(res, net_tx.max.max(10.0)),
                color: tertiary,
            },
        ),
    ];

    if let Some(ref net) = history.latest_network {
        net_children.push(Widget::new(
            4105,
            WidgetKind::Label {
                text: format!(
                    "Active Link: {}  •  SSID: {}  •  IP: {}",
                    net.interface.as_deref().unwrap_or("none"),
                    net.active_ssid.as_deref().unwrap_or("wired/offline"),
                    net.ip_address.as_deref().unwrap_or("—")
                ),
                font_size: 12.0,
                color: on_surface,
            },
        ));
    }

    if interfaces.is_empty() {
        net_children.push(Widget::new(
            4110,
            WidgetKind::Label {
                text: "No /proc/net/dev interface rates collected yet.".into(),
                font_size: 12.0,
                color: muted,
            },
        ));
    } else {
        for (idx, iface) in interfaces.iter().take(8).enumerate() {
            net_children.push(Widget::new(
                4110 + idx as u64,
                WidgetKind::Label {
                    text: format!(
                        "  {:12}  RX {:>8.1} KiB/s ({:.0} pps)  •  TX {:>8.1} KiB/s ({:.0} pps)  •  err={}/{} drop={}/{}",
                        iface.interface,
                        iface.rx_kib_s,
                        iface.rx_packets_s,
                        iface.tx_kib_s,
                        iface.tx_packets_s,
                        iface.rx_errors,
                        iface.tx_errors,
                        iface.rx_drops,
                        iface.tx_drops
                    ),
                    font_size: 11.5,
                    color: muted,
                },
            ));
        }
    }

    Widget::new(
        400,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(8.0),
        gap: 10.0,
        ..Default::default()
    })
    .with_children(vec![
        Widget::new(
            4000,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(12.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(disk_children),
        Widget::new(
            4100,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(12.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(net_children),
    ])
}
