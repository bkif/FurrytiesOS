//! Bluetooth controller, discoverability, and A2DP codec preference UI page.

use crate::schema::{BluetoothAudioCodec, NetworkSettings};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_bluetooth_page(network: &NetworkSettings, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let codecs = [
        (BluetoothAudioCodec::Ldac, "LDAC (990 kbps)"),
        (BluetoothAudioCodec::AptxHd, "aptX HD"),
        (BluetoothAudioCodec::Aac, "AAC"),
        (BluetoothAudioCodec::SbcXq, "SBC-XQ"),
    ];
    let codec_buttons: Vec<Widget> = codecs
        .iter()
        .enumerate()
        .map(|(idx, (codec, label))| {
            let mark = if *codec == network.bluetooth_codec { "• " } else { "" };
            Widget::new(
                5100 + idx as u64,
                WidgetKind::Button {
                    label: format!("{mark}{label}"),
                    action_id: format!("settings.bluetooth.codec.{}", codec.as_str()),
                    radii: CornerRadii::PILL,
                },
            )
        })
        .collect();

    vec![
        Widget::new(
            5001,
            WidgetKind::Label {
                text: format!(
                    "Bluetooth & Wireless Audio  •  Preferred Codec: {}",
                    network.bluetooth_codec.as_str().to_ascii_uppercase()
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            5002,
            WidgetKind::Toggle {
                checked: network.bluetooth_enabled,
                label: "Bluetooth Controller Powered".into(),
                action_id: "settings.bluetooth.enabled".into(),
            },
        ),
        Widget::new(
            5003,
            WidgetKind::Toggle {
                checked: network.bluetooth_discoverable,
                label: "Discoverable to Nearby Devices (3 min window)".into(),
                action_id: "settings.bluetooth.discoverable".into(),
            },
        ),
        Widget::new(
            5004,
            WidgetKind::Toggle {
                checked: network.bluetooth_auto_connect_audio,
                label: "Auto-Connect Paired PipeWire A2DP Audio Sinks".into(),
                action_id: "settings.bluetooth.auto_connect".into(),
            },
        ),
        Widget::new(
            5010,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(6.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(codec_buttons),
        Widget::new(
            5011,
            WidgetKind::Label {
                text: "BlueZ 5 D-Bus integration managed via furrytiesd + WirePlumber.".into(),
                font_size: 11.5,
                color: if network.bluetooth_enabled { primary } else { muted },
            },
        ),
    ]
}
