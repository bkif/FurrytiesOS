//! `380px` Liquid Glass Control Center drawer orchestrating Wi-Fi, Bluetooth,
//! PipeWire audio, brightness, performance profiles, and Matugen/Glass live tuning.

pub mod audio_panel;
pub mod bluetooth_panel;
pub mod profile_panel;
pub mod theme_panel;
pub mod wifi_panel;

use crate::control_center::audio_panel::AudioPanel;
use crate::control_center::bluetooth_panel::BluetoothPanel;
use crate::control_center::profile_panel::ProfilePanel;
use crate::control_center::theme_panel::ThemePanel;
use crate::control_center::wifi_panel::WifiPanel;
use furryties_ipc::protocol::Request;
use furryties_ipc::types::{PerformanceProfile, SystemStatus, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};

pub const CONTROL_CENTER_WIDTH_PX: f32 = 380.0;

/// Expandable sub-panel identifier (mutually exclusive accordion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCenterTab {
    None,
    Wifi,
    Bluetooth,
    Audio,
    Theme,
}

/// Complete Control Center overlay state.
#[derive(Debug)]
pub struct ControlCenter {
    pub visible: bool,
    pub slide_spring: Spring1D,
    pub active_tab: ControlCenterTab,
    pub wifi: WifiPanel,
    pub bluetooth: BluetoothPanel,
    pub audio: AudioPanel,
    pub profile: ProfilePanel,
    pub theme_panel: ThemePanel,
}

impl ControlCenter {
    pub fn new() -> Self {
        Self {
            visible: false,
            slide_spring: Spring1D::new(0.0, SpringConfig::SNAPPY),
            active_tab: ControlCenterTab::None,
            wifi: WifiPanel::new(),
            bluetooth: BluetoothPanel::new(),
            audio: AudioPanel::new(),
            profile: ProfilePanel::new(),
            theme_panel: ThemePanel::new(),
        }
    }

    pub fn toggle(&mut self) {
        self.set_visible(!self.visible);
    }

    pub fn set_visible(&mut self, open: bool) {
        self.visible = open;
        self.slide_spring.set_target(if open { 1.0 } else { 0.0 });
    }

    pub fn step(&mut self, dt: f32) {
        self.slide_spring.step(dt);
    }

    pub fn expand_tab(&mut self, tab: ControlCenterTab) {
        self.active_tab = if self.active_tab == tab {
            ControlCenterTab::None
        } else {
            tab
        };
        self.wifi.expanded = self.active_tab == ControlCenterTab::Wifi;
        self.bluetooth.expanded = self.active_tab == ControlCenterTab::Bluetooth;
        self.audio.expanded = self.active_tab == ControlCenterTab::Audio;
        self.theme_panel.expanded = self.active_tab == ControlCenterTab::Theme;
    }

    /// Translates a widget `action_id` from the Control Center into an IPC [`Request`].
    pub fn dispatch_action(&mut self, action_id: &str, status: &SystemStatus) -> Option<Request> {
        match action_id {
            "wifi:toggle" => {
                if status.network.connected {
                    Some(Request::DisconnectWifi)
                } else {
                    self.wifi.scanning = true;
                    Some(Request::ScanWifi)
                }
            }
            "bt:toggle" => Some(BluetoothPanel::toggle_power_request(&status.bluetooth)),
            "profile:gaming" => Some(ProfilePanel::select_request(PerformanceProfile::Gaming)),
            "profile:dev-ai" => Some(ProfilePanel::select_request(PerformanceProfile::DevAi)),
            "profile:silent" => Some(ProfilePanel::select_request(PerformanceProfile::Silent)),
            "theme:toggle_dark" => Some(ThemePanel::toggle_dark_mode_request(&status.theme)),
            _ => {
                if let Some(hex) = action_id.strip_prefix("theme:seed:") {
                    return Some(ThemePanel::preset_request(hex, status.theme.dark_mode));
                }
                if let Some(addr) = action_id.strip_prefix("bt:connect:") {
                    return Some(self.bluetooth.connect_request(addr));
                }
                if let Some(ssid) = action_id.strip_prefix("wifi:select:") {
                    if let Some(ap) = status
                        .network
                        .available_wifi
                        .iter()
                        .find(|a| a.ssid == ssid)
                    {
                        return self.wifi.begin_connect(ap);
                    }
                }
                None
            }
        }
    }

    pub fn build_tree(&self, status: &SystemStatus, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        Widget::new(
            500,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(16.0),
            gap: 10.0,
            width: Some(CONTROL_CENTER_WIDTH_PX),
            ..Default::default()
        })
        .with_children(vec![
            Widget::new(
                501,
                WidgetKind::Label {
                    text: format!("Control Center — {}", status.profile),
                    font_size: 16.0,
                    color: on_surface,
                },
            ),
            self.wifi.build_widget(&status.network, theme),
            self.bluetooth.build_widget(&status.bluetooth, theme),
            self.audio.build_widget(&status.audio, theme),
            Widget::new(
                505,
                WidgetKind::Slider {
                    value: status.brightness,
                    min: 0.05,
                    max: 1.0,
                    action_id: "display:brightness".into(),
                },
            ),
            self.profile.build_widget(status.profile, theme),
            self.theme_panel.build_widget(theme),
        ])
    }
}

impl Default for ControlCenter {
    fn default() -> Self {
        Self::new()
    }
}
