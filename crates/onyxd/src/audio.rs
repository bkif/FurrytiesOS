//! PipeWire audio control via `wpctl` for default sink/source volume and mute.

use onyx_ipc::types::{AudioState, AudioTarget};
use std::process::Command;
use tracing::warn;

/// Queries the current PipeWire default sink and source state via `wpctl`.
pub fn query_audio_state() -> AudioState {
    let (sink_vol, sink_muted) = query_wpctl_target("@DEFAULT_AUDIO_SINK@").unwrap_or((0.65, false));
    let (src_vol, src_muted) = query_wpctl_target("@DEFAULT_AUDIO_SOURCE@").unwrap_or((0.80, false));
    AudioState {
        sink_name: "PipeWire Default Sink".into(),
        sink_volume: sink_vol,
        sink_muted,
        source_name: "PipeWire Default Source".into(),
        source_volume: src_vol,
        source_muted: src_muted,
    }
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
    let vol = line
        .split_whitespace()
        .nth(1)?
        .parse::<f32>()
        .ok()?;
    Some((vol, muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_output() {
        assert_eq!(parse_wpctl_volume("Volume: 0.72\n"), Some((0.72, false)));
        assert_eq!(parse_wpctl_volume("Volume: 0.40 [MUTED]\n"), Some((0.40, true)));
    }
}
