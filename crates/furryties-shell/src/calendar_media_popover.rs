//! Interactive TopBar Calendar & MPRIS2 Media Player popover for `furryties-shell`.
//!
//! Combines:
//! - A Gregorian/ISO-8601 monthly calendar grid (Monday-first Swiss/European layout,
//!   ISO week numbers `W01..W53`, leap-year accurate, month/year navigation, day
//!   selection, and event dot badges)
//! - Live `/proc/uptime` parser formatting human-readable system uptime badges
//! - MPRIS2 D-Bus media player state (`Playing`/`Paused`/`Stopped`, track metadata,
//!   progress scrubbing, loop/shuffle state, multi-player switcher, and `playerctl`
//!   command emission for `Previous`, `PlayPause`, `Next`, `Seek`, and `Position`)

use chrono::{Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Playback status reported by an MPRIS2 media player (`org.mpris.MediaPlayer2.Player`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MprisPlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// MPRIS2 loop mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MprisLoopStatus {
    #[default]
    None,
    Track,
    Playlist,
}

impl MprisLoopStatus {
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Playlist,
            Self::Playlist => Self::Track,
            Self::Track => Self::None,
        }
    }

    pub fn as_playerctl_arg(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Track => "Track",
            Self::Playlist => "Playlist",
        }
    }
}

/// Track metadata & live playback state for one active MPRIS2 player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MprisPlayerState {
    pub player_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub status: MprisPlaybackStatus,
    pub position_secs: f64,
    pub length_secs: f64,
    pub loop_status: MprisLoopStatus,
    pub shuffle: bool,
    pub can_go_previous: bool,
    pub can_go_next: bool,
    pub can_seek: bool,
}

impl MprisPlayerState {
    /// Returns normalized playback progress in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if self.length_secs <= 0.0 {
            return 0.0;
        }
        (self.position_secs / self.length_secs).clamp(0.0, 1.0) as f32
    }

    /// Formats `MM:SS / MM:SS` elapsed and total time strings.
    pub fn formatted_time_pair(&self) -> (String, String) {
        (format_mm_ss(self.position_secs), format_mm_ss(self.length_secs))
    }
}

/// Outbound media control action dispatched to `playerctl` or D-Bus.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaControlAction {
    Previous { player: String },
    PlayPause { player: String },
    Next { player: String },
    SetPosition { player: String, seconds: f64 },
    SetLoop { player: String, mode: MprisLoopStatus },
    SetShuffle { player: String, enabled: bool },
}

impl MediaControlAction {
    /// Formats a `playerctl` argv vector ready for process execution.
    pub fn to_playerctl_argv(&self) -> Vec<String> {
        match self {
            Self::Previous { player } => {
                vec!["playerctl".into(), "-p".into(), player.clone(), "previous".into()]
            }
            Self::PlayPause { player } => {
                vec!["playerctl".into(), "-p".into(), player.clone(), "play-pause".into()]
            }
            Self::Next { player } => {
                vec!["playerctl".into(), "-p".into(), player.clone(), "next".into()]
            }
            Self::SetPosition { player, seconds } => vec![
                "playerctl".into(),
                "-p".into(),
                player.clone(),
                "position".into(),
                format!("{:.1}", seconds.max(0.0)),
            ],
            Self::SetLoop { player, mode } => vec![
                "playerctl".into(),
                "-p".into(),
                player.clone(),
                "loop".into(),
                mode.as_playerctl_arg().into(),
            ],
            Self::SetShuffle { player, enabled } => vec![
                "playerctl".into(),
                "-p".into(),
                player.clone(),
                "shuffle".into(),
                if *enabled { "On" } else { "Off" }.into(),
            ],
        }
    }
}

/// One day cell inside the 6x7 monthly calendar matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarCell {
    pub date: NaiveDate,
    pub day: u32,
    pub in_display_month: bool,
    pub is_today: bool,
    pub is_selected: bool,
    pub event_count: usize,
}

/// One Monday-to-Sunday calendar week row tagged with its ISO-8601 week number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarWeekRow {
    pub iso_week: u32,
    pub days: [CalendarCell; 7],
}

/// Calendar event reminder badge stored per date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub title: String,
    pub time_hhmm: Option<String>,
}

/// Stateful TopBar Calendar & MPRIS2 Media popover owned by `ShellState`.
#[derive(Debug, Clone)]
pub struct CalendarMediaPopover {
    pub visible: bool,
    pub today: NaiveDate,
    pub display_year: i32,
    pub display_month: u32,
    pub selected_date: NaiveDate,
    pub events: BTreeMap<NaiveDate, Vec<CalendarEvent>>,
    pub uptime_secs: u64,
    pub players: Vec<MprisPlayerState>,
    pub active_player_idx: usize,
}

impl Default for CalendarMediaPopover {
    fn default() -> Self {
        let today = Utc::now().date_naive();
        Self::new(today)
    }
}

impl CalendarMediaPopover {
    pub fn new(today: NaiveDate) -> Self {
        Self {
            visible: false,
            today,
            display_year: today.year(),
            display_month: today.month(),
            selected_date: today,
            events: BTreeMap::new(),
            uptime_secs: 0,
            players: Vec::new(),
            active_player_idx: 0,
        }
    }

    pub fn open(&mut self) {
        self.visible = true;
        self.refresh_uptime_from_proc();
    }

    pub fn close(&mut self) {
        self.visible = false;
    }

    pub fn prev_month(&mut self) {
        if self.display_month == 1 {
            self.display_year -= 1;
            self.display_month = 12;
        } else {
            self.display_month -= 1;
        }
    }

    pub fn next_month(&mut self) {
        if self.display_month == 12 {
            self.display_year += 1;
            self.display_month = 1;
        } else {
            self.display_month += 1;
        }
    }

    pub fn jump_to_today(&mut self) {
        self.display_year = self.today.year();
        self.display_month = self.today.month();
        self.selected_date = self.today;
    }

    pub fn select_date(&mut self, date: NaiveDate) {
        self.selected_date = date;
        self.display_year = date.year();
        self.display_month = date.month();
    }

    pub fn add_event(&mut self, date: NaiveDate, title: impl Into<String>, time_hhmm: Option<String>) {
        self.events.entry(date).or_default().push(CalendarEvent {
            title: title.into(),
            time_hhmm,
        });
    }

    pub fn selected_day_events(&self) -> &[CalendarEvent] {
        self.events
            .get(&self.selected_date)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Generates the 6-week (42-day) Monday-first Gregorian grid for `(display_year, display_month)`.
    pub fn build_month_grid(&self) -> Vec<CalendarWeekRow> {
        let first = NaiveDate::from_ymd_opt(self.display_year, self.display_month, 1)
            .unwrap_or(self.today);
        let weekday_offset = first.weekday().num_days_from_monday() as i64;
        let start = first - chrono::Duration::days(weekday_offset);

        let mut rows = Vec::with_capacity(6);
        for week in 0..6 {
            let week_start = start + chrono::Duration::days(week * 7);
            let iso_week = week_start.iso_week().week();
            let days = std::array::from_fn(|col| {
                let date = week_start + chrono::Duration::days(col as i64);
                let event_count = self.events.get(&date).map_or(0, Vec::len);
                CalendarCell {
                    date,
                    day: date.day(),
                    in_display_month: date.year() == self.display_year
                        && date.month() == self.display_month,
                    is_today: date == self.today,
                    is_selected: date == self.selected_date,
                    event_count,
                }
            });
            rows.push(CalendarWeekRow { iso_week, days });
        }
        rows
    }

    /// Reads `/proc/uptime` when available on Linux to update `self.uptime_secs`.
    pub fn refresh_uptime_from_proc(&mut self) {
        if let Ok(raw) = std::fs::read_to_string("/proc/uptime") {
            if let Some(secs) = parse_proc_uptime(&raw) {
                self.uptime_secs = secs;
            }
        }
    }

    pub fn formatted_uptime_badge(&self) -> String {
        format_uptime_duration(self.uptime_secs)
    }

    /// Replaces tracked MPRIS2 players while preserving the currently selected player if still active.
    pub fn sync_players(&mut self, players: Vec<MprisPlayerState>) {
        let prev_name = self.active_player().map(|p| p.player_name.clone());
        self.players = players;
        if let Some(name) = prev_name {
            if let Some(idx) = self.players.iter().position(|p| p.player_name == name) {
                self.active_player_idx = idx;
                return;
            }
        }
        self.active_player_idx = 0;
    }

    pub fn active_player(&self) -> Option<&MprisPlayerState> {
        self.players.get(self.active_player_idx)
    }

    pub fn cycle_player(&mut self) -> Option<&MprisPlayerState> {
        if self.players.is_empty() {
            return None;
        }
        self.active_player_idx = (self.active_player_idx + 1) % self.players.len();
        self.active_player()
    }

    /// Advances playback position smoothly on the active player while `Playing`.
    pub fn step(&mut self, dt_secs: f32) {
        if let Some(p) = self.players.get_mut(self.active_player_idx) {
            if p.status == MprisPlaybackStatus::Playing {
                p.position_secs = (p.position_secs + f64::from(dt_secs.max(0.0)))
                    .min(p.length_secs.max(p.position_secs));
            }
        }
    }

    pub fn play_pause(&mut self) -> Option<MediaControlAction> {
        let p = self.players.get_mut(self.active_player_idx)?;
        p.status = match p.status {
            MprisPlaybackStatus::Playing => MprisPlaybackStatus::Paused,
            MprisPlaybackStatus::Paused | MprisPlaybackStatus::Stopped => {
                MprisPlaybackStatus::Playing
            }
        };
        Some(MediaControlAction::PlayPause {
            player: p.player_name.clone(),
        })
    }

    pub fn next_track(&self) -> Option<MediaControlAction> {
        let p = self.active_player()?;
        if !p.can_go_next {
            return None;
        }
        Some(MediaControlAction::Next {
            player: p.player_name.clone(),
        })
    }

    pub fn previous_track(&self) -> Option<MediaControlAction> {
        let p = self.active_player()?;
        if !p.can_go_previous {
            return None;
        }
        Some(MediaControlAction::Previous {
            player: p.player_name.clone(),
        })
    }

    pub fn scrub_fraction(&mut self, fraction: f32) -> Option<MediaControlAction> {
        let p = self.players.get_mut(self.active_player_idx)?;
        if !p.can_seek || p.length_secs <= 0.0 {
            return None;
        }
        let target = f64::from(fraction.clamp(0.0, 1.0)) * p.length_secs;
        p.position_secs = target;
        Some(MediaControlAction::SetPosition {
            player: p.player_name.clone(),
            seconds: target,
        })
    }

    pub fn cycle_loop(&mut self) -> Option<MediaControlAction> {
        let p = self.players.get_mut(self.active_player_idx)?;
        p.loop_status = p.loop_status.next();
        Some(MediaControlAction::SetLoop {
            player: p.player_name.clone(),
            mode: p.loop_status,
        })
    }

    pub fn toggle_shuffle(&mut self) -> Option<MediaControlAction> {
        let p = self.players.get_mut(self.active_player_idx)?;
        p.shuffle = !p.shuffle;
        Some(MediaControlAction::SetShuffle {
            player: p.player_name.clone(),
            enabled: p.shuffle,
        })
    }
}

/// Parses the first field of `/proc/uptime` into whole uptime seconds.
pub fn parse_proc_uptime(raw: &str) -> Option<u64> {
    let first = raw.split_whitespace().next()?;
    let secs: f64 = first.parse().ok()?;
    if secs.is_finite() && secs >= 0.0 {
        Some(secs.floor() as u64)
    } else {
        None
    }
}

/// Formats uptime seconds into a compact badge string (`3d 14h 22m`, `4h 12m`, or `9m`).
pub fn format_uptime_duration(total_secs: u64) -> String {
    let days = total_secs / 86_400;
    let hours = (total_secs % 86_400) / 3_600;
    let mins = (total_secs % 3_600) / 60;
    if days > 0 {
        format!("up {days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("up {hours}h {mins}m")
    } else {
        format!("up {mins}m")
    }
}

/// Formats track position seconds as `M:SS` or `H:MM:SS`.
pub fn format_mm_ss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_year_calendar_grid_and_navigation_work() {
        let today = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let mut pop = CalendarMediaPopover::new(today);
        pop.add_event(today, "Leap Day Release", Some("14:00".into()));

        let grid = pop.build_month_grid();
        assert_eq!(grid.len(), 6);
        let feb29 = grid
            .iter()
            .flat_map(|r| r.days.iter())
            .find(|c| c.date == today)
            .unwrap();
        assert!(feb29.is_today);
        assert!(feb29.in_display_month);
        assert_eq!(feb29.event_count, 1);

        pop.next_month();
        assert_eq!((pop.display_year, pop.display_month), (2024, 3));
        pop.prev_month();
        assert_eq!((pop.display_year, pop.display_month), (2024, 2));
    }

    #[test]
    fn uptime_parser_and_mpris_media_controls_work() {
        assert_eq!(parse_proc_uptime("123456.78 98765.43\n"), Some(123_456));
        assert_eq!(format_uptime_duration(123_456), "up 1d 10h 17m");

        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let mut pop = CalendarMediaPopover::new(today);
        pop.sync_players(vec![MprisPlayerState {
            player_name: "spotify".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            art_url: None,
            status: MprisPlaybackStatus::Playing,
            position_secs: 60.0,
            length_secs: 240.0,
            loop_status: MprisLoopStatus::None,
            shuffle: false,
            can_go_previous: true,
            can_go_next: true,
            can_seek: true,
        }]);

        pop.step(30.0);
        assert!((pop.active_player().unwrap().progress() - 0.375).abs() < 0.001);

        let scrub = pop.scrub_fraction(0.5).unwrap();
        assert_eq!(
            scrub.to_playerctl_argv(),
            vec!["playerctl", "-p", "spotify", "position", "120.0"]
        );

        let toggle = pop.play_pause().unwrap();
        assert_eq!(
            toggle.to_playerctl_argv(),
            vec!["playerctl", "-p", "spotify", "play-pause"]
        );
        assert_eq!(pop.active_player().unwrap().status, MprisPlaybackStatus::Paused);
    }
}
