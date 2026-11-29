//! Wi-Fi sub-panel inside the Control Center drawer: sorted AP list, signal bars,
//! security badge, password entry dialog, and NetworkManager IPC request builder.

use furryties_ipc::protocol::Request;
use furryties_ipc::types::{NetworkState, ThemeTokens, WifiNetwork};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Wi-Fi connection panel UI state.
#[derive(Debug, Default)]
pub struct WifiPanel {
    pub expanded: bool,
    pub scanning: bool,
    pub pending_ssid: Option<String>,
    pub password_input: String,
    pub error_message: Option<String>,
}

impl WifiPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns available Wi-Fi access points sorted with active first, then strongest signal.
    pub fn sorted_networks<'a>(&self, net: &'a NetworkState) -> Vec<&'a WifiNetwork> {
        let mut list: Vec<&WifiNetwork> = net.available_wifi.iter().collect();
        list.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| b.signal_strength.cmp(&a.signal_strength))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        list
    }

    pub fn begin_connect(&mut self, ap: &WifiNetwork) -> Option<Request> {
        self.error_message = None;
        if ap.secured {
            self.pending_ssid = Some(ap.ssid.clone());
            self.password_input.clear();
            None
        } else {
            self.pending_ssid = None;
            Some(Request::ConnectWifi {
                ssid: ap.ssid.clone(),
                password: None,
            })
        }
    }

    pub fn submit_password(&mut self) -> Result<Request, String> {
        let ssid = self
            .pending_ssid
            .clone()
            .ok_or_else(|| "no pending Wi-Fi network selected".to_string())?;
        if self.password_input.len() < 8 {
            let msg = "WPA passphrase must be at least 8 characters".to_string();
            self.error_message = Some(msg.clone());
            return Err(msg);
        }
        let pass = self.password_input.clone();
        self.password_input.clear();
        self.pending_ssid = None;
        self.error_message = None;
        Ok(Request::ConnectWifi {
            ssid,
            password: Some(pass),
        })
    }

    pub fn signal_bars(strength: u8) -> &'static str {
        match strength {
            80..=100 => "▂▄▆█",
            55..=79 => "▂▄▆_",
            30..=54 => "▂▄__",
            1..=29 => "▂___",
            _ => "____",
        }
    }

    pub fn build_widget(&self, net: &NetworkState, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let error_col = ColorRGBA::from_hex(&theme.error, 1.0);

        let header_label = match &net.active_ssid {
            Some(ssid) if net.connected => format!("Wi-Fi · {ssid}"),
            _ => "Wi-Fi · Disconnected".into(),
        };

        let mut children = vec![Widget::new(
            520,
            WidgetKind::Toggle {
                checked: net.connected,
                label: header_label,
                action_id: "wifi:toggle".into(),
            },
        )];

        if self.expanded {
            let nets = self.sorted_networks(net);
            if self.scanning {
                children.push(Widget::new(
                    521,
                    WidgetKind::Label {
                        text: "Scanning wireless channels…".into(),
                        font_size: 12.0,
                        color: on_surface.with_alpha(0.75),
                    },
                ));
            } else if nets.is_empty() {
                children.push(Widget::new(
                    521,
                    WidgetKind::Label {
                        text: "No networks found (hardware fallback or airplane mode)".into(),
                        font_size: 12.0,
                        color: on_surface.with_alpha(0.7),
                    },
                ));
            } else {
                for (i, ap) in nets.iter().take(6).enumerate() {
                    let lock = if ap.secured { "🔒" } else { "○" };
                    let active = if ap.active { " ✓" } else { "" };
                    children.push(Widget::new(
                        522 + i as u64,
                        WidgetKind::Button {
                            label: format!(
                                "{} {} {}{}",
                                Self::signal_bars(ap.signal_strength),
                                lock,
                                ap.ssid,
                                active
                            ),
                            action_id: format!("wifi:select:{}", ap.ssid),
                            radii: CornerRadii::uniform(10.0),
                        },
                    ));
                }
            }

            if let Some(err) = &self.error_message {
                children.push(Widget::new(
                    539,
                    WidgetKind::Label {
                        text: err.clone(),
                        font_size: 11.5,
                        color: error_col,
                    },
                ));
            }
        }

        Widget::new(
            519,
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
