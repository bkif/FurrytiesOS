//! `380px` Liquid Glass Control Center drawer for Wi-Fi, Bluetooth, PipeWire
//! volume & brightness sliders, `Gaming`/`Dev-IA`/`Silent` profiles, and theme switching.

use onyx_ipc::types::{PerformanceProfile, SystemStatus, ThemeTokens};
use onyx_ui::layout::{Direction, Edges, LayoutStyle};
use onyx_ui::math::{ColorRGBA, CornerRadii};
use onyx_ui::widget::{Widget, WidgetKind};

pub const CONTROL_CENTER_WIDTH_PX: f32 = 380.0;

/// Control Center overlay drawer state.
#[derive(Debug, Default)]
pub struct ControlCenter {
    pub visible: bool,
}

impl ControlCenter {
    pub fn new() -> Self {
        Self { visible: false }
    }

    pub fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    pub fn build_tree(&self, status: &SystemStatus, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let wifi_label = status
            .network
            .active_ssid
            .clone()
            .unwrap_or_else(|| "Wi-Fi Disconnected".into());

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
            gap: 12.0,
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
            Widget::new(
                502,
                WidgetKind::Toggle {
                    checked: status.network.connected,
                    label: wifi_label,
                    action_id: "wifi:toggle".into(),
                },
            ),
            Widget::new(
                503,
                WidgetKind::Toggle {
                    checked: status.bluetooth.powered,
                    label: "Bluetooth".into(),
                    action_id: "bt:toggle".into(),
                },
            ),
            Widget::new(
                504,
                WidgetKind::Slider {
                    value: status.audio.sink_volume,
                    min: 0.0,
                    max: 1.5,
                    action_id: "audio:volume".into(),
                },
            ),
            Widget::new(
                505,
                WidgetKind::Slider {
                    value: status.brightness,
                    min: 0.05,
                    max: 1.0,
                    action_id: "display:brightness".into(),
                },
            ),
            Widget::new(
                506,
                WidgetKind::Button {
                    label: format!(
                        "Gaming{}",
                        if status.profile == PerformanceProfile::Gaming { " *" } else { "" }
                    ),
                    action_id: "profile:gaming".into(),
                    radii: CornerRadii::PILL,
                },
            ),
            Widget::new(
                507,
                WidgetKind::Button {
                    label: format!(
                        "Dev-IA{}",
                        if status.profile == PerformanceProfile::DevAi { " *" } else { "" }
                    ),
                    action_id: "profile:dev-ai".into(),
                    radii: CornerRadii::PILL,
                },
            ),
            Widget::new(
                508,
                WidgetKind::Button {
                    label: format!(
                        "Silent{}",
                        if status.profile == PerformanceProfile::Silent { " *" } else { "" }
                    ),
                    action_id: "profile:silent".into(),
                    radii: CornerRadii::PILL,
                },
            ),
        ])
    }
}
