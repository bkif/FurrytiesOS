//! Top Bar clock, ISO-8601 Monday-first calendar grid generator, world clocks,
//! and integrated Pomodoro focus timer.

use chrono::{Datelike, FixedOffset, Local, NaiveDate, Utc};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::ColorRGBA;
use furryties_ui::widget::{Widget, WidgetKind};

/// World clock timezone entry shown inside the calendar popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldClock {
    pub label: String,
    pub offset_minutes: i32,
}

impl WorldClock {
    pub fn format_now(&self) -> String {
        let tz = FixedOffset::east_opt(self.offset_minutes * 60)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset valid"));
        Utc::now().with_timezone(&tz).format("%H:%M").to_string()
    }
}

/// Phase of the built-in Pomodoro focus timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Idle,
    Focus,
    ShortBreak,
    LongBreak,
}

/// Pomodoro timer embedded in the Top Bar clock capsule.
#[derive(Debug, Clone)]
pub struct PomodoroTimer {
    pub phase: PomodoroPhase,
    pub remaining_secs: f32,
    pub completed_cycles: u32,
    pub paused: bool,
    pub focus_duration_secs: f32,
    pub short_break_secs: f32,
    pub long_break_secs: f32,
}

impl PomodoroTimer {
    pub fn new() -> Self {
        Self {
            phase: PomodoroPhase::Idle,
            remaining_secs: 25.0 * 60.0,
            completed_cycles: 0,
            paused: false,
            focus_duration_secs: 25.0 * 60.0,
            short_break_secs: 5.0 * 60.0,
            long_break_secs: 15.0 * 60.0,
        }
    }

    pub fn start_focus(&mut self) {
        self.phase = PomodoroPhase::Focus;
        self.remaining_secs = self.focus_duration_secs;
        self.paused = false;
    }

    pub fn toggle_pause(&mut self) {
        if self.phase != PomodoroPhase::Idle {
            self.paused = !self.paused;
        }
    }

    pub fn reset(&mut self) {
        self.phase = PomodoroPhase::Idle;
        self.remaining_secs = self.focus_duration_secs;
        self.paused = false;
    }

    /// Advances the timer by `dt` seconds. Returns `Some(new_phase)` when a phase finishes.
    pub fn tick(&mut self, dt: f32) -> Option<PomodoroPhase> {
        if self.phase == PomodoroPhase::Idle || self.paused {
            return None;
        }
        self.remaining_secs -= dt;
        if self.remaining_secs > 0.0 {
            return None;
        }
        match self.phase {
            PomodoroPhase::Focus => {
                self.completed_cycles += 1;
                if self.completed_cycles % 4 == 0 {
                    self.phase = PomodoroPhase::LongBreak;
                    self.remaining_secs = self.long_break_secs;
                } else {
                    self.phase = PomodoroPhase::ShortBreak;
                    self.remaining_secs = self.short_break_secs;
                }
                Some(self.phase)
            }
            PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak => {
                self.phase = PomodoroPhase::Focus;
                self.remaining_secs = self.focus_duration_secs;
                Some(self.phase)
            }
            PomodoroPhase::Idle => None,
        }
    }

    pub fn formatted_remaining(&self) -> String {
        let total = self.remaining_secs.max(0.0) as u32;
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

impl Default for PomodoroTimer {
    fn default() -> Self {
        Self::new()
    }
}

/// Top Bar clock + calendar popover state.
#[derive(Debug, Clone)]
pub struct ClockModule {
    pub show_seconds: bool,
    pub use_24h: bool,
    pub calendar_open: bool,
    pub viewed_year: i32,
    pub viewed_month: u32,
    pub world_clocks: Vec<WorldClock>,
    pub pomodoro: PomodoroTimer,
}

impl ClockModule {
    pub fn new() -> Self {
        let today = Local::now().date_naive();
        Self {
            show_seconds: false,
            use_24h: true,
            calendar_open: false,
            viewed_year: today.year(),
            viewed_month: today.month(),
            world_clocks: vec![
                WorldClock {
                    label: "Geneva".into(),
                    offset_minutes: 60,
                },
                WorldClock {
                    label: "UTC".into(),
                    offset_minutes: 0,
                },
                WorldClock {
                    label: "New York".into(),
                    offset_minutes: -300,
                },
                WorldClock {
                    label: "Tokyo".into(),
                    offset_minutes: 540,
                },
            ],
            pomodoro: PomodoroTimer::new(),
        }
    }

    pub fn formatted_clock(&self) -> String {
        let fmt = match (self.use_24h, self.show_seconds) {
            (true, true) => "%a %d %b  %H:%M:%S",
            (true, false) => "%a %d %b  %H:%M",
            (false, true) => "%a %d %b  %I:%M:%S %p",
            (false, false) => "%a %d %b  %I:%M %p",
        };
        let base = Local::now().format(fmt).to_string();
        if self.pomodoro.phase != PomodoroPhase::Idle {
            format!("{base}  [{}]", self.pomodoro.formatted_remaining())
        } else {
            base
        }
    }

    pub fn next_month(&mut self) {
        if self.viewed_month == 12 {
            self.viewed_month = 1;
            self.viewed_year += 1;
        } else {
            self.viewed_month += 1;
        }
    }

    pub fn prev_month(&mut self) {
        if self.viewed_month == 1 {
            self.viewed_month = 12;
            self.viewed_year -= 1;
        } else {
            self.viewed_month -= 1;
        }
    }

    /// Generates a 6x7 ISO Monday-first calendar grid of `(NaiveDate, in_current_month)`.
    pub fn calendar_grid(&self) -> Vec<Vec<(NaiveDate, bool)>> {
        calendar_month_grid(self.viewed_year, self.viewed_month)
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        Widget::new(
            40,
            WidgetKind::Label {
                text: self.formatted_clock(),
                font_size: 13.0,
                color: on_surface,
            },
        )
    }
}

impl Default for ClockModule {
    fn default() -> Self {
        Self::new()
    }
}

/// Computes a 6-week (42-day) Monday-first ISO calendar grid for `(year, month)`.
pub fn calendar_month_grid(year: i32, month: u32) -> Vec<Vec<(NaiveDate, bool)>> {
    let first = NaiveDate::from_ymd_opt(year, month.clamp(1, 12), 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("fallback date valid"));
    let leading = first.weekday().num_days_from_monday() as i64;
    let start = first - chrono::Duration::days(leading);

    let mut weeks = Vec::with_capacity(6);
    for w in 0..6 {
        let mut row = Vec::with_capacity(7);
        for d in 0..7 {
            let date = start + chrono::Duration::days((w * 7 + d) as i64);
            row.push((date, date.month() == first.month()));
        }
        weeks.push(row);
    }
    weeks
}
