//! Bluetooth sub-panel inside the Control Center drawer: BlueZ adapter toggle,
//! paired & discovered devices with battery gauges, and quick connect actions.

use furryties_ipc::protocol::Request;
use furryties_ipc::types::{BluetoothDevice, BluetoothState, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Bluetooth device drawer state.
#[derive(Debug, Default)]
pub struct BluetoothPanel {
    pub expanded: bool,
    pub busy_address: Option<String>,
}

impl BluetoothPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sorted_devices<'a>(&self, bt: &'a BluetoothState) -> Vec<&'a BluetoothDevice> {
        let mut list: Vec<&BluetoothDevice> = bt.devices.iter().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| a.name.cmp(&b.name))
        });
        list
    }

    pub fn toggle_power_request(bt: &BluetoothState) -> Request {
        Request::SetBluetoothPower {
            powered: !bt.powered,
        }
    }

    pub fn connect_request(&mut self, address: &str) -> Request {
        self.busy_address = Some(address.to_string());
        Request::ConnectBluetooth {
            address: address.to_string(),
        }
    }

    pub fn connected_count(bt: &BluetoothState) -> usize {
        bt.devices.iter().filter(|d| d.connected).count()
    }

    pub fn build_widget(&self, bt: &BluetoothState, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let connected = Self::connected_count(bt);
        let label = if !bt.powered {
            "Bluetooth · Off".into()
        } else if connected > 0 {
            format!("Bluetooth · {connected} connected")
        } else {
            "Bluetooth · On".into()
        };

        let mut children = vec![Widget::new(
            540,
            WidgetKind::Toggle {
                checked: bt.powered,
                label,
                action_id: "bt:toggle".into(),
            },
        )];

        if self.expanded && bt.powered {
            let devs = self.sorted_devices(bt);
            if devs.is_empty() {
                children.push(Widget::new(
                    541,
                    WidgetKind::Label {
                        text: if bt.discovering {
                            "Discovering nearby Bluetooth devices…".into()
                        } else {
                            "No paired Bluetooth devices".into()
                        },
                        font_size: 12.0,
                        color: on_surface.with_alpha(0.7),
                    },
                ));
            } else {
                for (idx, dev) in devs.iter().take(6).enumerate() {
                    let bat = dev
                        .battery_percent
                        .map(|b| format!(" · {b}%"))
                        .unwrap_or_default();
                    let status = if dev.connected {
                        "Connected"
                    } else if dev.paired {
                        "Paired"
                    } else {
                        "Available"
                    };
                    children.push(Widget::new(
                        542 + idx as u64,
                        WidgetKind::Button {
                            label: format!("{} ({status}{bat})", dev.name),
                            action_id: format!("bt:connect:{}", dev.address),
                            radii: CornerRadii::uniform(10.0),
                        },
                    ));
                }
            }
        }

        Widget::new(
            538,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(10.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(children)
    }
}
