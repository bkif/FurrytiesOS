//! PipeWire sink/source/stream enumeration and control via `wpctl`.

use crate::audio::mixer::{AudioNode, AudioNodeKind, AudioStream};
use furryties_ipc::types::{AudioState, AudioTarget};
use std::process::Command;
use tracing::warn;

/// Snapshot parsed from `wpctl status` listing sinks, sources, and active streams.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipeWireTopology {
    pub sinks: Vec<AudioNode>,
    pub sources: Vec<AudioNode>,
    pub streams: Vec<AudioStream>,
}

/// Queries the current PipeWire default sink and source state via `wpctl`.
pub fn query_audio_state() -> AudioState {
    let topology = query_topology();
    let default_sink = topology.sinks.iter().find(|n| n.is_default);
    let default_source = topology.sources.iter().find(|n| n.is_default);

    let (sink_vol, sink_muted) = query_wpctl_target("@DEFAULT_AUDIO_SINK@")
        .or_else(|| default_sink.map(|s| (s.volume, s.muted)))
        .unwrap_or((0.65, false));
    let (src_vol, src_muted) = query_wpctl_target("@DEFAULT_AUDIO_SOURCE@")
        .or_else(|| default_source.map(|s| (s.volume, s.muted)))
        .unwrap_or((0.80, false));

    AudioState {
        sink_name: default_sink
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "PipeWire Default Sink".into()),
        sink_volume: sink_vol,
        sink_muted,
        source_name: default_source
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "PipeWire Default Source".into()),
        source_volume: src_vol,
        source_muted: src_muted,
    }
}

/// Queries full sink/source/stream PipeWire topology via `wpctl status`.
pub fn query_topology() -> PipeWireTopology {
    let Ok(out) = Command::new("wpctl").arg("status").output() else {
        return PipeWireTopology::default();
    };
    if !out.status.success() {
        return PipeWireTopology::default();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_wpctl_status(&stdout)
}

/// Sets volume (`0.0..=1.5`) and mute state for the requested [`AudioTarget`].
pub fn set_audio(target: AudioTarget, level: f32, muted: bool) -> AudioState {
    let wp_target = match target {
        AudioTarget::DefaultSink => "@DEFAULT_AUDIO_SINK@",
        AudioTarget::DefaultSource => "@DEFAULT_AUDIO_SOURCE@",
    };
    let clamped = level.clamp(0.0, 1.5);
    let vol_arg = format!("{clamped:.2}");
    let mute_arg = if muted { "1" } else { "0" };

    if let Err(err) = Command::new("wpctl")
        .args(["set-volume", wp_target, &vol_arg])
        .status()
    {
        warn!(?err, "wpctl set-volume failed");
    }
    if let Err(err) = Command::new("wpctl")
        .args(["set-mute", wp_target, mute_arg])
        .status()
    {
        warn!(?err, "wpctl set-mute failed");
    }

    let mut state = query_audio_state();
    match target {
        AudioTarget::DefaultSink => {
            state.sink_volume = clamped;
            state.sink_muted = muted;
        }
        AudioTarget::DefaultSource => {
            state.source_volume = clamped;
            state.source_muted = muted;
        }
    }
    state
}

/// Switches the active default PipeWire sink or source node by numeric node ID.
pub fn set_default_node(node_id: u32) -> bool {
    Command::new("wpctl")
        .args(["set-default", &node_id.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Adjusts volume and mute for an individual PipeWire node or app stream ID.
pub fn set_node_volume(node_id: u32, level: f32, muted: bool) -> bool {
    let id_str = node_id.to_string();
    let vol_str = format!("{:.2}", level.clamp(0.0, 1.5));
    let mute_str = if muted { "1" } else { "0" };
    let v_ok = Command::new("wpctl")
        .args(["set-volume", &id_str, &vol_str])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let m_ok = Command::new("wpctl")
        .args(["set-mute", &id_str, mute_str])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    v_ok && m_ok
}

fn query_wpctl_target(target: &str) -> Option<(f32, bool)> {
    let out = Command::new("wpctl")
        .args(["get-volume", target])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_wpctl_volume(&stdout)
}

pub fn parse_wpctl_volume(line: &str) -> Option<(f32, bool)> {
    let muted = line.contains("[MUTED]");
    let vol = line.split_whitespace().nth(1)?.parse::<f32>().ok()?;
    Some((vol, muted))
}

/// Parses the `Audio` tree produced by `wpctl status` into sinks, sources, and streams.
pub fn parse_wpctl_status(output: &str) -> PipeWireTopology {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Sinks,
        Sources,
        Streams,
    }

    let mut topo = PipeWireTopology::default();
    let mut in_audio = false;
    let mut section = Section::None;

    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        if trimmed == "Audio" {
            in_audio = true;
            section = Section::None;
            continue;
        }
        if trimmed == "Video" || trimmed == "Settings" {
            in_audio = false;
            section = Section::None;
            continue;
        }
        if !in_audio {
            continue;
        }

        let cleaned = trimmed
            .trim_start_matches(['├', '─', '│', '└', ' '])
            .trim();
        if cleaned.starts_with("Sinks:") {
            section = Section::Sinks;
            continue;
        } else if cleaned.starts_with("Sources:") {
            section = Section::Sources;
            continue;
        } else if cleaned.starts_with("Streams:") {
            section = Section::Streams;
            continue;
        } else if cleaned.ends_with(':') {
            section = Section::None;
            continue;
        }

        if cleaned.is_empty() {
            continue;
        }

        match section {
            Section::Sinks | Section::Sources => {
                if let Some(node) = parse_wpctl_node_line(
                    cleaned,
                    if section == Section::Sinks {
                        AudioNodeKind::Sink
                    } else {
                        AudioNodeKind::Source
                    },
                ) {
                    if section == Section::Sinks {
                        topo.sinks.push(node);
                    } else {
                        topo.sources.push(node);
                    }
                }
            }
            Section::Streams => {
                if let Some(stream) = parse_wpctl_stream_line(cleaned) {
                    topo.streams.push(stream);
                }
            }
            Section::None => {}
        }
    }

    topo
}

fn parse_wpctl_node_line(line: &str, kind: AudioNodeKind) -> Option<AudioNode> {
    let (is_default, rest) = if let Some(r) = line.strip_prefix('*') {
        (true, r.trim())
    } else {
        (false, line.trim())
    };
    let (id_part, tail) = rest.split_once('.')?;
    let id = id_part.trim().parse::<u32>().ok()?;

    let (name_part, vol_part) = match tail.split_once('[') {
        Some((n, v)) => (n.trim(), Some(v.trim_end_matches(']'))),
        None => (tail.trim(), None),
    };

    let (volume, muted) = if let Some(vp) = vol_part {
        let muted = vp.contains("MUTED");
        let vol = vp
            .split_whitespace()
            .find_map(|tok| tok.strip_prefix("vol:").unwrap_or(tok).parse::<f32>().ok())
            .unwrap_or(1.0);
        (vol, muted)
    } else {
        (1.0, false)
    };

    Some(AudioNode {
        id,
        name: name_part.to_string(),
        kind,
        volume,
        muted,
        is_default,
    })
}

fn parse_wpctl_stream_line(line: &str) -> Option<AudioStream> {
    let (id_part, tail) = line.split_once('.')?;
    let id = id_part.trim().parse::<u32>().ok()?;
    let app_name = tail.split('[').next()?.trim().to_string();
    if app_name.is_empty() || app_name.contains('>') {
        return None;
    }
    Some(AudioStream {
        id,
        app_name,
        volume: 1.0,
        muted: false,
        target_sink_id: None,
    })
}
