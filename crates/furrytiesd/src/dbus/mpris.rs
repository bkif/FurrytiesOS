//! MPRIS2 media player discovery and playback control (`playerctl` / session D-Bus).

use std::process::Command;

/// Playback transport state reported by an MPRIS2 player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlaybackStatus {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "playing" => Self::Playing,
            "paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Active media track metadata for the Top Bar media pill and Control Center.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaTrackInfo {
    pub player_name: String,
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position_secs: u64,
    pub length_secs: u64,
}

/// Transport control action forwarded to the active MPRIS2 player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    Stop,
}

impl MediaCommand {
    pub fn as_playerctl_arg(self) -> &'static str {
        match self {
            Self::PlayPause => "play-pause",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Stop => "stop",
        }
    }
}

/// Queries the currently active MPRIS2 player via `playerctl`.
pub fn query_active_media() -> Option<MediaTrackInfo> {
    let out = Command::new("playerctl")
        .args([
            "metadata",
            "--format",
            "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{album}}\t{{position}}\t{{mpris:length}}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    parse_playerctl_tsv(line.trim())
}

/// Dispatches a media playback command via `playerctl`.
pub fn send_media_command(cmd: MediaCommand) -> bool {
    Command::new("playerctl")
        .arg(cmd.as_playerctl_arg())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Parses tab-separated metadata from `playerctl metadata --format ...`.
pub fn parse_playerctl_tsv(line: &str) -> Option<MediaTrackInfo> {
    let cols: Vec<&str> = line.split('\t').collect();
    if cols.len() < 5 {
        return None;
    }
    let pos_us = cols.get(5).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    let len_us = cols.get(6).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    Some(MediaTrackInfo {
        player_name: cols[0].trim().to_string(),
        status: PlaybackStatus::parse(cols[1]),
        title: cols[2].trim().to_string(),
        artist: cols[3].trim().to_string(),
        album: cols[4].trim().to_string(),
        position_secs: pos_us / 1_000_000,
        length_secs: len_us / 1_000_000,
    })
}
