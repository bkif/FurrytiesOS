//! PipeWire per-application stream & hardware sink/source volume mixer panel
//! for `furryties-shell`.
//!
//! Parses live `pw-dump` JSON graphs (extracting `Audio/Sink`, `Audio/Source`,
//! `Stream/Output/Audio`, and `Stream/Input/Audio` nodes along with default
//! device metadata), maintains interactive volume/mute state, and synthesizes
//! both `wpctl` CLI invocations and `furrytiesd` IPC [`Request::SetVolume`] calls.

use anyhow::{Context, Result};
use furryties_ipc::protocol::Request;
use furryties_ipc::types::{AudioState, AudioTarget};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Classification of a PipeWire audio graph node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioNodeKind {
    Sink,
    Source,
    StreamOutput,
    StreamInput,
}

/// Live audio device or application stream rendered inside the mixer panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipeWireAudioNode {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub app_name: Option<String>,
    pub kind: AudioNodeKind,
    /// Linear volume scalar (`0.0..=1.5`, where `1.0` = 100%).
    pub volume: f32,
    pub muted: bool,
    pub is_default: bool,
}

/// Outbound command produced when the user adjusts a slider, mute toggle, or default device.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerAction {
    SetNodeVolume { id: u32, volume: f32 },
    ToggleNodeMute { id: u32, muted: bool },
    SetDefaultSink { id: u32 },
    SetDefaultSource { id: u32 },
}

impl MixerAction {
    /// Formats the corresponding `wpctl` command-line arguments for PipeWire execution.
    pub fn to_wpctl_args(&self) -> Vec<String> {
        match *self {
            Self::SetNodeVolume { id, volume } => vec![
                "set-volume".into(),
                id.to_string(),
                format!("{:.2}", volume.clamp(0.0, 1.5)),
            ],
            Self::ToggleNodeMute { id, muted } => vec![
                "set-mute".into(),
                id.to_string(),
                if muted { "1" } else { "0" }.into(),
            ],
            Self::SetDefaultSink { id } | Self::SetDefaultSource { id } => {
                vec!["set-default".into(), id.to_string()]
            }
        }
    }
}

/// Interactive PipeWire mixer state owned by `furryties-shell`.
#[derive(Debug, Clone, Default)]
pub struct AudioMixerPanel {
    pub visible: bool,
    pub nodes: Vec<PipeWireAudioNode>,
    pub selected_node_id: Option<u32>,
    pub max_boost: f32,
}

impl AudioMixerPanel {
    pub fn new() -> Self {
        Self {
            visible: false,
            nodes: Vec::new(),
            selected_node_id: None,
            max_boost: 1.5,
        }
    }

    /// Replaces the mixer node list from a freshly parsed `pw-dump` JSON snapshot.
    pub fn apply_pw_dump(&mut self, raw_json: &str) -> Result<usize> {
        let parsed = parse_pw_dump_json(raw_json)?;
        self.nodes = parsed;
        if let Some(sel) = self.selected_node_id {
            if !self.nodes.iter().any(|n| n.id == sel) {
                self.selected_node_id = self.nodes.first().map(|n| n.id);
            }
        } else {
            self.selected_node_id = self.nodes.first().map(|n| n.id);
        }
        Ok(self.nodes.len())
    }

    /// Synchronizes default sink/source volume and mute flags from `furrytiesd`'s [`AudioState`].
    pub fn sync_daemon_audio(&mut self, state: &AudioState) {
        if let Some(sink) = self
            .nodes
            .iter_mut()
            .find(|n| n.kind == AudioNodeKind::Sink && n.is_default)
        {
            sink.volume = state.sink_volume.clamp(0.0, self.max_boost);
            sink.muted = state.sink_muted;
        }
        if let Some(src) = self
            .nodes
            .iter_mut()
            .find(|n| n.kind == AudioNodeKind::Source && n.is_default)
        {
            src.volume = state.source_volume.clamp(0.0, self.max_boost);
            src.muted = state.source_muted;
        }
    }

    pub fn sinks(&self) -> impl Iterator<Item = &PipeWireAudioNode> {
        self.nodes.iter().filter(|n| n.kind == AudioNodeKind::Sink)
    }

    pub fn sources(&self) -> impl Iterator<Item = &PipeWireAudioNode> {
        self.nodes
            .iter()
            .filter(|n| n.kind == AudioNodeKind::Source)
    }

    pub fn app_streams(&self) -> impl Iterator<Item = &PipeWireAudioNode> {
        self.nodes
            .iter()
            .filter(|n| matches!(n.kind, AudioNodeKind::StreamOutput | AudioNodeKind::StreamInput))
    }

    /// Adjusts a node's volume, returning the PipeWire [`MixerAction`] and optional daemon IPC request.
    pub fn set_node_volume(&mut self, id: u32, volume: f32) -> Option<(MixerAction, Option<Request>)> {
        let clamped = volume.clamp(0.0, self.max_boost);
        let node = self.nodes.iter_mut().find(|n| n.id == id)?;
        node.volume = clamped;
        let ipc = if node.is_default {
            match node.kind {
                AudioNodeKind::Sink => Some(Request::SetVolume {
                    target: AudioTarget::DefaultSink,
                    level: clamped,
                    muted: node.muted,
                }),
                AudioNodeKind::Source => Some(Request::SetVolume {
                    target: AudioTarget::DefaultSource,
                    level: clamped,
                    muted: node.muted,
                }),
                _ => None,
            }
        } else {
            None
        };
        Some((MixerAction::SetNodeVolume { id, volume: clamped }, ipc))
    }

    /// Toggles mute on a node, returning the [`MixerAction`] and optional daemon IPC request.
    pub fn toggle_mute(&mut self, id: u32) -> Option<(MixerAction, Option<Request>)> {
        let node = self.nodes.iter_mut().find(|n| n.id == id)?;
        node.muted = !node.muted;
        let muted = node.muted;
        let level = node.volume;
        let ipc = if node.is_default {
            match node.kind {
                AudioNodeKind::Sink => Some(Request::SetVolume {
                    target: AudioTarget::DefaultSink,
                    level,
                    muted,
                }),
                AudioNodeKind::Source => Some(Request::SetVolume {
                    target: AudioTarget::DefaultSource,
                    level,
                    muted,
                }),
                _ => None,
            }
        } else {
            None
        };
        Some((MixerAction::ToggleNodeMute { id, muted }, ipc))
    }

    /// Marks `id` as the active default sink or source and returns the corresponding [`MixerAction`].
    pub fn select_default_device(&mut self, id: u32) -> Option<MixerAction> {
        let kind = self.nodes.iter().find(|n| n.id == id)?.kind;
        if !matches!(kind, AudioNodeKind::Sink | AudioNodeKind::Source) {
            return None;
        }
        for node in &mut self.nodes {
            if node.kind == kind {
                node.is_default = node.id == id;
            }
        }
        match kind {
            AudioNodeKind::Sink => Some(MixerAction::SetDefaultSink { id }),
            AudioNodeKind::Source => Some(MixerAction::SetDefaultSource { id }),
            _ => None,
        }
    }

    /// Queries the local `pw-dump` binary when available to refresh live PipeWire state.
    pub fn refresh_from_system(&mut self) -> Result<usize> {
        let out = std::process::Command::new("pw-dump")
            .output()
            .context("failed to execute `pw-dump`")?;
        if !out.status.success() {
            anyhow::bail!("pw-dump exited with status {}", out.status);
        }
        let stdout = String::from_utf8(out.stdout).context("pw-dump emitted non-UTF-8 output")?;
        self.apply_pw_dump(&stdout)
    }
}

/// Parses a `pw-dump` JSON array into structured sinks, sources, and per-app audio streams.
pub fn parse_pw_dump_json(raw_json: &str) -> Result<Vec<PipeWireAudioNode>> {
    let root: Value = serde_json::from_str(raw_json).context("invalid pw-dump JSON")?;
    let objects = root
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("pw-dump root value must be a JSON array"))?;

    let mut default_sink_name: Option<String> = None;
    let mut default_source_name: Option<String> = None;

    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Metadata") {
            continue;
        }
        if let Some(entries) = obj.get("metadata").and_then(Value::as_array) {
            for entry in entries {
                let key = entry.get("key").and_then(Value::as_str).unwrap_or("");
                let name = entry
                    .get("value")
                    .and_then(|v| v.get("name"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                if key == "default.audio.sink" && name.is_some() {
                    default_sink_name = name;
                } else if key == "default.audio.source" && name.is_some() {
                    default_source_name = name;
                }
            }
        }
    }

    let mut nodes = Vec::new();
    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(id) = obj.get("id").and_then(Value::as_u64).map(|v| v as u32) else {
            continue;
        };
        let props = obj
            .get("info")
            .and_then(|i| i.get("props"))
            .and_then(Value::as_object);
        let Some(props) = props else {
            continue;
        };

        let media_class = props
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or("");
        let kind = match media_class {
            "Audio/Sink" => AudioNodeKind::Sink,
            "Audio/Source" => AudioNodeKind::Source,
            "Stream/Output/Audio" => AudioNodeKind::StreamOutput,
            "Stream/Input/Audio" => AudioNodeKind::StreamInput,
            _ => continue,
        };

        let name = props
            .get("node.name")
            .and_then(Value::as_str)
            .unwrap_or("unnamed-node")
            .to_string();
        let description = props
            .get("node.description")
            .or_else(|| props.get("node.nick"))
            .or_else(|| props.get("application.name"))
            .and_then(Value::as_str)
            .unwrap_or(&name)
            .to_string();
        let app_name = props
            .get("application.name")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let (volume, muted) = extract_node_volume_and_mute(obj);
        let is_default = match kind {
            AudioNodeKind::Sink => default_sink_name.as_deref() == Some(name.as_str()),
            AudioNodeKind::Source => default_source_name.as_deref() == Some(name.as_str()),
            _ => false,
        };

        nodes.push(PipeWireAudioNode {
            id,
            name,
            description,
            app_name,
            kind,
            volume,
            muted,
            is_default,
        });
    }

    nodes.sort_by_key(|n| {
        let rank = match n.kind {
            AudioNodeKind::Sink => 0u8,
            AudioNodeKind::Source => 1u8,
            AudioNodeKind::StreamOutput => 2u8,
            AudioNodeKind::StreamInput => 3u8,
        };
        (rank, !n.is_default, n.id)
    });

    Ok(nodes)
}

fn extract_node_volume_and_mute(obj: &Value) -> (f32, bool) {
    let params = obj
        .get("info")
        .and_then(|i| i.get("params"))
        .and_then(|p| p.get("Props"))
        .and_then(Value::as_array);

    let mut volume = 1.0f32;
    let mut muted = false;

    if let Some(prop_list) = params {
        for entry in prop_list {
            if let Some(m) = entry.get("mute").and_then(Value::as_bool) {
                muted = m;
            }
            if let Some(vols) = entry.get("channelVolumes").and_then(Value::as_array) {
                let mut sum = 0.0f64;
                let mut cnt = 0usize;
                for v in vols {
                    if let Some(f) = v.as_f64() {
                        sum += f.max(0.0).cbrt();
                        cnt += 1;
                    }
                }
                if cnt > 0 {
                    volume = ((sum / cnt as f64) as f32).clamp(0.0, 1.5);
                }
            } else if let Some(v) = entry.get("volume").and_then(Value::as_f64) {
                volume = (v.max(0.0).cbrt() as f32).clamp(0.0, 1.5);
            }
        }
    }

    (volume, muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PW_DUMP: &str = r#"[
      {
        "id": 30,
        "type": "PipeWire:Interface:Metadata",
        "metadata": [
          { "key": "default.audio.sink", "value": { "name": "alsa_output.pci.analog" } },
          { "key": "default.audio.source", "value": { "name": "alsa_input.usb.mic" } }
        ]
      },
      {
        "id": 42,
        "type": "PipeWire:Interface:Node",
        "info": {
          "props": {
            "media.class": "Audio/Sink",
            "node.name": "alsa_output.pci.analog",
            "node.description": "Built-in Audio Analog Stereo"
          },
          "params": {
            "Props": [
              { "mute": false, "channelVolumes": [0.512, 0.512] }
            ]
          }
        }
      },
      {
        "id": 55,
        "type": "PipeWire:Interface:Node",
        "info": {
          "props": {
            "media.class": "Audio/Source",
            "node.name": "alsa_input.usb.mic",
            "node.description": "USB Studio Microphone"
          },
          "params": {
            "Props": [
              { "mute": true, "volume": 1.0 }
            ]
          }
        }
      },
      {
        "id": 88,
        "type": "PipeWire:Interface:Node",
        "info": {
          "props": {
            "media.class": "Stream/Output/Audio",
            "node.name": "Firefox",
            "application.name": "Firefox"
          },
          "params": {
            "Props": [
              { "mute": false, "channelVolumes": [0.216, 0.216] }
            ]
          }
        }
      }
    ]"#;

    #[test]
    fn parses_pw_dump_sinks_sources_and_app_streams() {
        let mut panel = AudioMixerPanel::new();
        let count = panel.apply_pw_dump(SAMPLE_PW_DUMP).unwrap();
        assert_eq!(count, 3);

        let sink = panel.sinks().next().unwrap();
        assert_eq!(sink.id, 42);
        assert!(sink.is_default);
        assert!((sink.volume - 0.8).abs() < 0.01);

        let src = panel.sources().next().unwrap();
        assert_eq!(src.id, 55);
        assert!(src.is_default);
        assert!(src.muted);

        let app = panel.app_streams().next().unwrap();
        assert_eq!(app.app_name.as_deref(), Some("Firefox"));
        assert!((app.volume - 0.6).abs() < 0.01);
    }

    #[test]
    fn volume_mute_and_default_switch_emit_wpctl_and_ipc() {
        let mut panel = AudioMixerPanel::new();
        panel.apply_pw_dump(SAMPLE_PW_DUMP).unwrap();

        let (act, ipc) = panel.set_node_volume(42, 1.25).unwrap();
        assert_eq!(act.to_wpctl_args(), vec!["set-volume", "42", "1.25"]);
        assert!(matches!(
            ipc,
            Some(Request::SetVolume {
                target: AudioTarget::DefaultSink,
                level,
                muted: false
            }) if (level - 1.25).abs() < 0.001
        ));

        let (mute_act, mute_ipc) = panel.toggle_mute(88).unwrap();
        assert_eq!(mute_act.to_wpctl_args(), vec!["set-mute", "88", "1"]);
        assert!(mute_ipc.is_none());
    }
}
