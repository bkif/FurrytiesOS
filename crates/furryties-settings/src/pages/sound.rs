//! PipeWire / WirePlumber sound mixer, quantum latency tuning, and RNNoise mic DSP UI page.

use crate::schema::{AudioSettings, PipeWireLatencyProfile};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_sound_page(audio: &AudioSettings, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let profiles = [
        (PipeWireLatencyProfile::StudioLowLatency, "Studio (64 / 1.3ms)"),
        (PipeWireLatencyProfile::Balanced, "Balanced (256 / 5.3ms)"),
        (PipeWireLatencyProfile::PowerSaving, "Power Save (1024 / 21ms)"),
    ];
    let latency_btns: Vec<Widget> = profiles
        .iter()
        .enumerate()
        .map(|(idx, (prof, label))| {
            let mark = if *prof == audio.latency_profile { "• " } else { "" };
            Widget::new(
                6100 + idx as u64,
                WidgetKind::Button {
                    label: format!("{mark}{label}"),
                    action_id: format!("settings.audio.latency.{}", prof.as_str()),
                    radii: CornerRadii::PILL,
                },
            )
        })
        .collect();

    vec![
        Widget::new(
            6001,
            WidgetKind::Label {
                text: format!(
                    "Sound & PipeWire  •  {} Hz  •  Quantum {} ({:.2} ms)",
                    audio.sample_rate_hz,
                    audio.latency_profile.quantum(),
                    audio.latency_profile.latency_ms()
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            6002,
            WidgetKind::Label {
                text: format!(
                    "Master Output ({}) — {:.0}% {}",
                    audio.default_sink,
                    audio.output_volume_pct,
                    if audio.output_muted { "[MUTED]" } else { "" }
                ),
                font_size: 12.5,
                color: primary,
            },
        ),
        Widget::new(
            6003,
            WidgetKind::Slider {
                value: audio.output_volume_pct,
                min: 0.0,
                max: if audio.allow_overamplification { 150.0 } else { 100.0 },
                action_id: "settings.audio.output_volume".into(),
            },
        ),
        Widget::new(
            6004,
            WidgetKind::Toggle {
                checked: audio.output_muted,
                label: "Mute Master Output".into(),
                action_id: "settings.audio.output_muted".into(),
            },
        ),
        Widget::new(
            6005,
            WidgetKind::Toggle {
                checked: audio.allow_overamplification,
                label: "Allow Software Over-Amplification (up to 150%)".into(),
                action_id: "settings.audio.overamp".into(),
            },
        ),
        Widget::new(
            6006,
            WidgetKind::Label {
                text: format!(
                    "Microphone Input ({}) — Gain {:.0}%",
                    audio.default_source, audio.input_gain_pct
                ),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            6007,
            WidgetKind::Slider {
                value: audio.input_gain_pct,
                min: 0.0,
                max: 125.0,
                action_id: "settings.audio.input_gain".into(),
            },
        ),
        Widget::new(
            6008,
            WidgetKind::Toggle {
                checked: audio.mic_rnnoise_suppression,
                label: "Real-Time RNNoise Neural Voice Denoising".into(),
                action_id: "settings.audio.rnnoise".into(),
            },
        ),
        Widget::new(
            6010,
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
        .with_children(latency_btns),
    ]
}
