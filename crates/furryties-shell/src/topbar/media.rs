//! MPRIS2 media playback capsule for the Top Bar with live elapsed-time
//! interpolation, multi-player switching, and transport controls.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{AlignItems, Direction, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use serde::{Deserialize, Serialize};

/// MPRIS2 playback status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// Active media track metadata reported by an MPRIS2 player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaPlayerState {
    pub bus_name: String,
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: PlaybackStatus,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub volume: f32,
}

impl MediaPlayerState {
    pub fn progress_ratio(&self) -> f32 {
        if self.duration_secs <= 0.0 {
            return 0.0;
        }
        (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
    }

    pub fn capsule_text(&self) -> String {
        let icon = match self.status {
            PlaybackStatus::Playing => "▶",
            PlaybackStatus::Paused => "⏸",
            PlaybackStatus::Stopped => "■",
        };
        if self.artist.is_empty() {
            format!("{icon} {}", self.title)
        } else {
            format!("{icon} {} — {}", self.artist, self.title)
        }
    }
}

/// Media transport action emitted from the Top Bar or Lockscreen capsule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    SeekRelativeSecs(i32),
}

/// Manages active MPRIS2 players and interpolates playback progress smoothly at 60fps.
#[derive(Debug, Default)]
pub struct MediaCapsule {
    pub players: Vec<MediaPlayerState>,
    pub active_index: usize,
}

impl MediaCapsule {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert_player(&mut self, player: MediaPlayerState) {
        if let Some(existing) = self
            .players
            .iter_mut()
            .find(|p| p.bus_name == player.bus_name)
        {
            *existing = player;
        } else {
            self.players.push(player);
        }
        if self.active_index >= self.players.len() && !self.players.is_empty() {
            self.active_index = 0;
        }
    }

    pub fn remove_player(&mut self, bus_name: &str) {
        self.players.retain(|p| p.bus_name != bus_name);
        if self.active_index >= self.players.len() {
            self.active_index = self.players.len().saturating_sub(1);
        }
    }

    pub fn active(&self) -> Option<&MediaPlayerState> {
        self.players.get(self.active_index)
    }

    pub fn cycle_player(&mut self) {
        if !self.players.is_empty() {
            self.active_index = (self.active_index + 1) % self.players.len();
        }
    }

    pub fn apply_command(&mut self, cmd: MediaCommand) -> bool {
        let Some(p) = self.players.get_mut(self.active_index) else {
            return false;
        };
        match cmd {
            MediaCommand::PlayPause => {
                p.status = match p.status {
                    PlaybackStatus::Playing => PlaybackStatus::Paused,
                    PlaybackStatus::Paused | PlaybackStatus::Stopped => PlaybackStatus::Playing,
                };
            }
            MediaCommand::Next => {
                if !p.can_next {
                    return false;
                }
                p.position_secs = 0.0;
            }
            MediaCommand::Previous => {
                if !p.can_prev {
                    return false;
                }
                p.position_secs = 0.0;
            }
            MediaCommand::SeekRelativeSecs(delta) => {
                p.position_secs = (p.position_secs + delta as f64).clamp(0.0, p.duration_secs.max(0.0));
            }
        }
        true
    }

    pub fn step(&mut self, dt: f32) {
        for p in &mut self.players {
            if p.status == PlaybackStatus::Playing {
                p.position_secs += dt as f64;
                if p.duration_secs > 0.0 && p.position_secs > p.duration_secs {
                    p.position_secs = p.duration_secs;
                }
            }
        }
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Option<Widget> {
        let active = self.active()?;
        if active.status == PlaybackStatus::Stopped && active.title.is_empty() {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 0.95);
        Some(
            Widget::new(
                25,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::PILL,
                    tint_override: Some(ColorRGBA::from_hex(&theme.primary_container, 0.35)),
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Row,
                gap: 6.0,
                align_items: AlignItems::Center,
                ..Default::default()
            })
            .with_children(vec![
                Widget::new(
                    26,
                    WidgetKind::Button {
                        label: active.capsule_text(),
                        action_id: "media:play_pause".into(),
                        radii: CornerRadii::PILL,
                    },
                ),
                Widget::new(
                    27,
                    WidgetKind::Label {
                        text: format!("{:.0}%", active.progress_ratio() * 100.0),
                        font_size: 11.0,
                        color: on_surface.with_alpha(0.7),
                    },
                ),
            ]),
        )
    }
}
