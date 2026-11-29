//! PipeWire audio sub-panel inside the Control Center drawer: master sink/source
//! sliders, overdrive (>100%..=150%) guard, per-app stream mixer, and mute toggles.

use furryties_ipc::protocol::Request;
use furryties_ipc::types::{AudioState, AudioTarget, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Individual PipeWire client playback stream (e.g., Firefox, Spotify, Steam).
#[derive(Debug, Clone, PartialEq)]
pub struct AppAudioStream {
    pub stream_id: u32,
    pub app_name: String,
    pub volume: f32,
    pub muted: bool,
    pub peak_level: f32,
}

/// PipeWire output/input device option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevicePort {
    pub node_id: u32,
    pub description: String,
    pub is_default: bool,
}

/// PipeWire mixer panel inside the Control Center.
#[derive(Debug, Default)]
pub struct AudioPanel {
    pub expanded: bool,
    pub allow_overdrive: bool,
    pub sinks: Vec<AudioDevicePort>,
    pub streams: Vec<AppAudioStream>,
}

impl AudioPanel {
    pub fn new() -> Self {
        Self {
            expanded: false,
            allow_overdrive: true,
            sinks: Vec::new(),
            streams: Vec::new(),
        }
    }

    pub fn max_volume(&self) -> f32 {
        if self.allow_overdrive { 1.5 } else { 1.0 }
    }

    pub fn set_sink_volume_request(&self, level: f32, muted: bool) -> Request {
        Request::SetVolume {
            target: AudioTarget::DefaultSink,
            level: level.clamp(0.0, self.max_volume()),
            muted,
        }
    }

    pub fn set_source_volume_request(&self, level: f32, muted: bool) -> Request {
        Request::SetVolume {
            target: AudioTarget::DefaultSource,
            level: level.clamp(0.0, 1.0),
            muted,
        }
    }

    pub fn upsert_stream(&mut self, stream: AppAudioStream) {
        if let Some(existing) = self
            .streams
            .iter_mut()
            .find(|s| s.stream_id == stream.stream_id)
        {
            *existing = stream;
        } else {
            self.streams.push(stream);
        }
    }

    pub fn set_stream_volume(&mut self, stream_id: u32, volume: f32) -> bool {
        let max_vol = self.max_volume();
        if let Some(s) = self.streams.iter_mut().find(|s| s.stream_id == stream_id) {
            s.volume = volume.clamp(0.0, max_vol);
            return true;
        }
        false
    }

    pub fn build_widget(&self, audio: &AudioState, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let pct = (audio.sink_volume * 100.0).round() as u32;
        let sink_label = if audio.sink_name.is_empty() {
            format!("Output · {pct}%")
        } else {
            format!("{} · {pct}%", audio.sink_name)
        };

        let mut children = vec![
            Widget::new(
                560,
                WidgetKind::Label {
                    text: if audio.sink_muted {
                        format!("{sink_label} (Muted)")
                    } else {
                        sink_label
                    },
                    font_size: 12.5,
                    color: on_surface,
                },
            ),
            Widget::new(
                561,
                WidgetKind::Slider {
                    value: audio.sink_volume,
                    min: 0.0,
                    max: self.max_volume(),
                    action_id: "audio:volume".into(),
                },
            ),
        ];

        if self.expanded {
            let mic_pct = (audio.source_volume * 100.0).round() as u32;
            children.push(Widget::new(
                562,
                WidgetKind::Label {
                    text: format!(
                        "Input · {mic_pct}%{}",
                        if audio.source_muted { " (Muted)" } else { "" }
                    ),
                    font_size: 12.0,
                    color: on_surface.with_alpha(0.85),
                },
            ));
            children.push(Widget::new(
                563,
                WidgetKind::Slider {
                    value: audio.source_volume,
                    min: 0.0,
                    max: 1.0,
                    action_id: "audio:mic_volume".into(),
                },
            ));

            for (i, stream) in self.streams.iter().take(4).enumerate() {
                children.push(Widget::new(
                    565 + i as u64,
                    WidgetKind::Slider {
                        value: stream.volume,
                        min: 0.0,
                        max: self.max_volume(),
                        action_id: format!("audio:stream:{}", stream.stream_id),
                    },
                ));
            }
        }

        Widget::new(
            559,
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
