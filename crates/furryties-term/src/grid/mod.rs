//! Complete `TerminalGrid` combining primary & alternate screen buffers,
//! 10,000-line scrollback, scroll regions, tab stops, DEC modes, SGR palette,
//! OSC-8 hyperlinks, OSC-133 prompt marks, selection, regex search, and reflow.

pub mod buffer;
pub mod reflow;
pub mod scrollback;
pub mod search;
pub mod selection;

use crate::ansi::modes::TerminalModes;
use crate::ansi::osc::{OscEvent, OscProgressState};
use crate::ansi::sgr::{Palette256, SgrState};
use crate::config::CursorStyle;
use crate::grid::buffer::{Cell, GridRow, HyperlinkTable, SavedCursor};
use crate::grid::reflow::reflow_grid;
use crate::grid::scrollback::ScrollbackHistory;
use crate::grid::search::GridSearchState;
use crate::grid::selection::Selection;
use furryties_ipc::types::ThemeTokens;
use regex::Regex;
use std::collections::VecDeque;

pub use crate::grid::scrollback::MAX_SCROLLBACK;

/// Complete terminal state & screen buffer driven by [`crate::ansi::AnsiProcessor`].
pub struct TerminalGrid {
    pub cols: usize,
    pub rows: usize,
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub cursor_style: CursorStyle,
    pub pending_wrap: bool,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub modes: TerminalModes,
    pub sgr: SgrState,
    pub palette: Palette256,
    pub active_fg: [u8; 3],
    pub active_bg: [u8; 3],
    pub lines: Vec<GridRow>,
    pub scrollback: ScrollbackHistory,
    alt_saved_screen: Option<Vec<GridRow>>,
    alt_saved_cursor: Option<SavedCursor>,
    saved_cursor: Option<SavedCursor>,
    tab_stops: Vec<bool>,
    last_printed_char: Option<char>,
    pub title: String,
    pub icon_title: String,
    pub working_dir: Option<String>,
    pub progress: OscProgressState,
    pub hyperlinks: HyperlinkTable,
    active_hyperlink_id: u32,
    pub selection: Option<Selection>,
    pub search: GridSearchState,
    pub bell_count: u64,
    pub clipboard_outbox: VecDeque<String>,
    pub pty_responses: VecDeque<Vec<u8>>,
}

impl TerminalGrid {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let palette = Palette256::default();
        let blank = Cell {
            fg: palette.default_fg,
            bg: palette.default_bg,
            ..Cell::default()
        };
        let mut grid = Self {
            cols,
            rows,
            cursor_col: 0,
            cursor_row: 0,
            cursor_style: CursorStyle::Beam,
            pending_wrap: false,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            modes: TerminalModes::default(),
            sgr: SgrState::default(),
            active_fg: palette.default_fg,
            active_bg: palette.default_bg,
            palette,
            lines: (0..rows).map(|_| GridRow::blank(cols, blank)).collect(),
            scrollback: ScrollbackHistory::default(),
            alt_saved_screen: None,
            alt_saved_cursor: None,
            saved_cursor: None,
            tab_stops: default_tab_stops(cols),
            last_printed_char: None,
            title: "Furryties Terminal".into(),
            icon_title: "Furryties Terminal".into(),
            working_dir: None,
            progress: OscProgressState::Hidden,
            hyperlinks: HyperlinkTable::new(),
            active_hyperlink_id: 0,
            selection: None,
            search: GridSearchState::new(),
            bell_count: 0,
            clipboard_outbox: VecDeque::new(),
            pty_responses: VecDeque::new(),
        };
        grid.sync_active_sgr_fields();
        grid
    }

    pub fn sync_theme(&mut self, theme: &ThemeTokens) {
        self.palette = Palette256::from_theme(theme);
        self.sync_active_sgr_fields();
        for row in &mut self.lines {
            row.dirty = true;
        }
    }

    pub fn sync_active_sgr_fields(&mut self) {
        self.active_fg = self.palette.resolve(self.sgr.fg, false);
        self.active_bg = self.palette.resolve(self.sgr.bg, true);
    }

    pub fn blank_cell(&self) -> Cell {
        Cell {
            ch: ' ',
            fg: self.palette.default_fg,
            bg: self.palette.resolve(self.sgr.bg, true),
            underline_rgb: None,
            flags: Default::default(),
            underline: Default::default(),
            hyperlink_id: 0,
        }
    }

    pub fn put_char(&mut self, ch: char) {
        if self.pending_wrap {
            if self.modes.auto_wrap {
                if let Some(r) = self.lines.get_mut(self.cursor_row) {
                    r.wrapped = true;
                }
                self.newline();
                self.cursor_col = 0;
            }
            self.pending_wrap = false;
        }

        if self.modes.insert_mode {
            self.insert_blank_chars(1);
        }

        let cell = Cell {
            ch,
            fg: self.active_fg,
            bg: self.active_bg,
            underline_rgb: self
                .sgr
                .underline_color
                .map(|c| self.palette.resolve(c, false)),
            flags: self.sgr.flags,
            underline: self.sgr.underline,
            hyperlink_id: self.active_hyperlink_id,
        };

        if let Some(row) = self.lines.get_mut(self.cursor_row) {
            if self.cursor_col < row.cells.len() {
                row.cells[self.cursor_col] = cell;
                row.dirty = true;
            }
        }
        self.last_printed_char = Some(ch);

        if self.cursor_col + 1 >= self.cols {
            if self.modes.auto_wrap {
                self.pending_wrap = true;
            }
        } else {
            self.cursor_col += 1;
        }
    }

    pub fn repeat_last_char(&mut self, count: usize) {
        if let Some(ch) = self.last_printed_char {
            for _ in 0..count.min(4096) {
                self.put_char(ch);
            }
        }
    }

    pub fn newline(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row == self.scroll_bottom {
            self.scroll_up_region(1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    pub fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row == self.scroll_top {
            self.scroll_down_region(1);
        } else {
            self.cursor_row = self.cursor_row.saturating_sub(1);
        }
    }

    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) {
        let t = top.min(self.rows.saturating_sub(1));
        let b = bottom.min(self.rows.saturating_sub(1));
        if t < b {
            self.scroll_top = t;
            self.scroll_bottom = b;
        } else {
            self.scroll_top = 0;
            self.scroll_bottom = self.rows.saturating_sub(1);
        }
        self.set_cursor_pos(0, 0);
    }

    pub fn scroll_up_region(&mut self, count: usize) {
        let blank = self.blank_cell();
        let full_screen_scroll = self.scroll_top == 0 && self.scroll_bottom + 1 == self.rows;
        for _ in 0..count.min(self.rows) {
            let evicted = self.lines.remove(self.scroll_top);
            if full_screen_scroll && !self.modes.alt_screen {
                self.scrollback.push(evicted);
            }
            self.lines
                .insert(self.scroll_bottom, GridRow::blank(self.cols, blank));
        }
        for r in self.scroll_top..=self.scroll_bottom {
            self.lines[r].dirty = true;
        }
    }

    pub fn scroll_down_region(&mut self, count: usize) {
        let blank = self.blank_cell();
        for _ in 0..count.min(self.rows) {
            self.lines.remove(self.scroll_bottom);
            self.lines
                .insert(self.scroll_top, GridRow::blank(self.cols, blank));
        }
        for r in self.scroll_top..=self.scroll_bottom {
            self.lines[r].dirty = true;
        }
    }

    pub fn move_cursor_up(&mut self, n: usize) {
        self.pending_wrap = false;
        let min_row = if self.cursor_row >= self.scroll_top {
            self.scroll_top
        } else {
            0
        };
        self.cursor_row = self.cursor_row.saturating_sub(n).max(min_row);
    }

    pub fn move_cursor_down(&mut self, n: usize) {
        self.pending_wrap = false;
        let max_row = if self.cursor_row <= self.scroll_bottom {
            self.scroll_bottom
        } else {
            self.rows - 1
        };
        self.cursor_row = (self.cursor_row + n).min(max_row);
    }

    pub fn move_cursor_left(&mut self, n: usize) {
        self.pending_wrap = false;
        self.cursor_col = self.cursor_col.saturating_sub(n);
    }

    pub fn move_cursor_right(&mut self, n: usize) {
        self.pending_wrap = false;
        self.cursor_col = (self.cursor_col + n).min(self.cols - 1);
    }

    pub fn set_cursor_col(&mut self, col: usize) {
        self.pending_wrap = false;
        self.cursor_col = col.min(self.cols - 1);
    }

    pub fn set_cursor_row(&mut self, row: usize) {
        self.pending_wrap = false;
        let target = if self.modes.origin_mode {
            (self.scroll_top + row).min(self.scroll_bottom)
        } else {
            row.min(self.rows - 1)
        };
        self.cursor_row = target;
    }

    pub fn set_cursor_pos(&mut self, row: usize, col: usize) {
        self.set_cursor_row(row);
        self.set_cursor_col(col);
    }

    pub fn clear_screen(&mut self) {
        let blank = self.blank_cell();
        for row in &mut self.lines {
            *row = GridRow::blank(self.cols, blank);
        }
        self.cursor_col = 0;
        self.cursor_row = 0;
        self.pending_wrap = false;
    }

    pub fn erase_display_below(&mut self) {
        self.erase_line_right();
        let blank = self.blank_cell();
        for r in (self.cursor_row + 1)..self.rows {
            self.lines[r] = GridRow::blank(self.cols, blank);
        }
    }

    pub fn erase_display_above(&mut self) {
        self.erase_line_left();
        let blank = self.blank_cell();
        for r in 0..self.cursor_row {
            self.lines[r] = GridRow::blank(self.cols, blank);
        }
    }

    pub fn erase_line_right(&mut self) {
        let blank = self.blank_cell();
        let row = &mut self.lines[self.cursor_row];
        for c in self.cursor_col..self.cols {
            row.cells[c] = blank;
        }
        row.wrapped = false;
        row.dirty = true;
    }

    pub fn erase_line_left(&mut self) {
        let blank = self.blank_cell();
        let row = &mut self.lines[self.cursor_row];
        for c in 0..=self.cursor_col.min(self.cols - 1) {
            row.cells[c] = blank;
        }
        row.dirty = true;
    }

    pub fn erase_line_all(&mut self) {
        let blank = self.blank_cell();
        self.lines[self.cursor_row] = GridRow::blank(self.cols, blank);
    }

    pub fn insert_blank_chars(&mut self, n: usize) {
        let blank = self.blank_cell();
        let row = &mut self.lines[self.cursor_row];
        let count = n.min(self.cols - self.cursor_col);
        for _ in 0..count {
            row.cells.pop();
            row.cells.insert(self.cursor_col, blank);
        }
        row.dirty = true;
    }

    pub fn delete_chars(&mut self, n: usize) {
        let blank = self.blank_cell();
        let row = &mut self.lines[self.cursor_row];
        let count = n.min(self.cols - self.cursor_col);
        for _ in 0..count {
            row.cells.remove(self.cursor_col);
            row.cells.push(blank);
        }
        row.dirty = true;
    }

    pub fn erase_chars(&mut self, n: usize) {
        let blank = self.blank_cell();
        let row = &mut self.lines[self.cursor_row];
        let end = (self.cursor_col + n).min(self.cols);
        for c in self.cursor_col..end {
            row.cells[c] = blank;
        }
        row.dirty = true;
    }

    pub fn insert_lines(&mut self, n: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let blank = self.blank_cell();
        let max_n = self.scroll_bottom - self.cursor_row + 1;
        for _ in 0..n.min(max_n) {
            self.lines.remove(self.scroll_bottom);
            self.lines
                .insert(self.cursor_row, GridRow::blank(self.cols, blank));
        }
        self.cursor_col = 0;
        self.pending_wrap = false;
    }

    pub fn delete_lines(&mut self, n: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let blank = self.blank_cell();
        let max_n = self.scroll_bottom - self.cursor_row + 1;
        for _ in 0..n.min(max_n) {
            self.lines.remove(self.cursor_row);
            self.lines
                .insert(self.scroll_bottom, GridRow::blank(self.cols, blank));
        }
        self.cursor_col = 0;
        self.pending_wrap = false;
    }

    pub fn tab_forward(&mut self) {
        self.pending_wrap = false;
        for col in (self.cursor_col + 1)..self.cols {
            if self.tab_stops.get(col).copied().unwrap_or(false) {
                self.cursor_col = col;
                return;
            }
        }
        self.cursor_col = self.cols - 1;
    }

    pub fn tab_backward(&mut self) {
        self.pending_wrap = false;
        for col in (0..self.cursor_col).rev() {
            if self.tab_stops.get(col).copied().unwrap_or(false) {
                self.cursor_col = col;
                return;
            }
        }
        self.cursor_col = 0;
    }

    pub fn set_tab_stop_at_cursor(&mut self) {
        if let Some(slot) = self.tab_stops.get_mut(self.cursor_col) {
            *slot = true;
        }
    }

    pub fn clear_tab_stop_at_cursor(&mut self) {
        if let Some(slot) = self.tab_stops.get_mut(self.cursor_col) {
            *slot = false;
        }
    }

    pub fn clear_all_tab_stops(&mut self) {
        for slot in &mut self.tab_stops {
            *slot = false;
        }
    }

    pub fn save_cursor(&mut self) {
        self.saved_cursor = Some(SavedCursor {
            col: self.cursor_col,
            row: self.cursor_row,
            sgr: self.sgr,
            origin_mode: self.modes.origin_mode,
            pending_wrap: self.pending_wrap,
        });
    }

    pub fn restore_cursor(&mut self) {
        if let Some(saved) = self.saved_cursor {
            self.cursor_col = saved.col.min(self.cols - 1);
            self.cursor_row = saved.row.min(self.rows - 1);
            self.sgr = saved.sgr;
            self.modes.origin_mode = saved.origin_mode;
            self.pending_wrap = saved.pending_wrap;
            self.sync_active_sgr_fields();
        }
    }

    pub fn enter_alt_screen(&mut self, save_cursor: bool, clear: bool) {
        if save_cursor {
            self.alt_saved_cursor = Some(SavedCursor {
                col: self.cursor_col,
                row: self.cursor_row,
                sgr: self.sgr,
                origin_mode: self.modes.origin_mode,
                pending_wrap: self.pending_wrap,
            });
        }
        self.alt_saved_screen = Some(self.lines.clone());
        if clear {
            self.clear_screen();
        }
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    pub fn leave_alt_screen(&mut self, restore_cursor: bool) {
        if let Some(primary) = self.alt_saved_screen.take() {
            self.lines = primary;
            for r in &mut self.lines {
                r.dirty = true;
            }
        }
        if restore_cursor {
            if let Some(saved) = self.alt_saved_cursor.take() {
                self.cursor_col = saved.col.min(self.cols - 1);
                self.cursor_row = saved.row.min(self.rows - 1);
                self.sgr = saved.sgr;
                self.modes.origin_mode = saved.origin_mode;
                self.pending_wrap = saved.pending_wrap;
                self.sync_active_sgr_fields();
            }
        }
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    pub fn full_reset(&mut self) {
        let cols = self.cols;
        let rows = self.rows;
        let pal = self.palette.clone();
        *self = Self::new(cols, rows);
        self.palette = pal;
        self.sync_active_sgr_fields();
    }

    /// Resizes the terminal to `(new_cols, new_rows)` with soft-wrap reflow on the primary screen.
    pub fn resize(&mut self, new_cols: usize, new_rows: usize) {
        let new_cols = new_cols.max(1);
        let new_rows = new_rows.max(1);
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }
        let blank = self.blank_cell();

        if self.modes.alt_screen {
            let mut resized = Vec::with_capacity(new_rows);
            for r in 0..new_rows {
                let mut row = self
                    .lines
                    .get(r)
                    .cloned()
                    .unwrap_or_else(|| GridRow::blank(new_cols, blank));
                row.cells.resize(new_cols, blank);
                row.dirty = true;
                resized.push(row);
            }
            self.lines = resized;
            self.cursor_row = self.cursor_row.min(new_rows - 1);
            self.cursor_col = self.cursor_col.min(new_cols - 1);
        } else {
            let abs_cursor_row = self.scrollback.len() + self.cursor_row;
            let mut all_rows: Vec<GridRow> = self.scrollback.iter().cloned().collect();
            all_rows.append(&mut self.lines);
            let outcome = reflow_grid(
                all_rows,
                abs_cursor_row,
                self.cursor_col,
                new_cols,
                new_rows,
                blank,
            );
            self.scrollback.replace_all(outcome.scrollback);
            self.lines = outcome.screen;
            self.cursor_row = outcome.cursor_row;
            self.cursor_col = outcome.cursor_col;
        }

        self.cols = new_cols;
        self.rows = new_rows;
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.pending_wrap = false;
        self.tab_stops = default_tab_stops(new_cols);
    }

    pub fn apply_osc_event(&mut self, ev: OscEvent) {
        match ev {
            OscEvent::SetTitle(t) => self.title = t,
            OscEvent::SetIconTitle(t) => self.icon_title = t,
            OscEvent::SetWorkingDir(dir) => self.working_dir = Some(dir),
            OscEvent::SetHyperlink { id, uri } => {
                self.active_hyperlink_id = match uri {
                    Some(u) => self.hyperlinks.intern(id, u),
                    None => 0,
                };
            }
            OscEvent::SetPaletteColor { index, rgb } => {
                self.palette.set_indexed(index, rgb);
                self.sync_active_sgr_fields();
            }
            OscEvent::SetDefaultFg(rgb) => {
                self.palette.default_fg = rgb;
                self.sync_active_sgr_fields();
            }
            OscEvent::SetDefaultBg(rgb) => {
                self.palette.default_bg = rgb;
                self.sync_active_sgr_fields();
            }
            OscEvent::SetCursorColor(rgb) => self.palette.cursor_color = rgb,
            OscEvent::ClipboardCopy { text, .. } => self.clipboard_outbox.push_back(text),
            OscEvent::Progress(p) => self.progress = p,
            OscEvent::PromptMark(mark) => {
                if let Some(row) = self.lines.get_mut(self.cursor_row) {
                    row.prompt_mark = Some(mark);
                }
            }
        }
    }

    pub fn push_pty_response(&mut self, bytes: &[u8]) {
        self.pty_responses.push_back(bytes.to_vec());
    }

    pub fn drain_pty_responses(&mut self) -> Vec<Vec<u8>> {
        self.pty_responses.drain(..).collect()
    }

    /// Total logical lines (`scrollback + visible screen`).
    pub fn total_lines(&self) -> usize {
        self.scrollback.len() + self.lines.len()
    }

    /// Accesses an absolute line where `0` is the oldest scrollback row.
    pub fn absolute_row(&self, abs_line: usize) -> Option<&GridRow> {
        let sb_len = self.scrollback.len();
        if abs_line < sb_len {
            self.scrollback.get(abs_line)
        } else {
            self.lines.get(abs_line - sb_len)
        }
    }

    /// Returns the slice of visible rows accounting for `scrollback.viewport_offset`.
    pub fn visible_rows(&self) -> Vec<(usize, &GridRow)> {
        let total = self.total_lines();
        let bottom = total.saturating_sub(self.scrollback.viewport_offset);
        let top = bottom.saturating_sub(self.rows);
        (top..bottom)
            .filter_map(|idx| self.absolute_row(idx).map(|r| (idx, r)))
            .collect()
    }

    /// Runs interactive incremental search and stores matches inside `self.search`.
    pub fn run_search(&mut self, query: &str) {
        let mut search = std::mem::take(&mut self.search);
        let sb_len = self.scrollback.len();
        let iter = self
            .scrollback
            .iter()
            .enumerate()
            .chain(self.lines.iter().enumerate().map(move |(i, r)| (sb_len + i, r)));
        search.run(query, iter);
        self.search = search;
    }

    /// Searches scrollback and visible lines using a regex pattern, returning
    /// matching `(abs_line_index, trimmed_line_text)` pairs.
    pub fn search_regex(&self, pattern: &str) -> Vec<(usize, String)> {
        let Ok(re) = Regex::new(pattern) else {
            return Vec::new();
        };
        let mut results = Vec::new();
        for (idx, row) in self.scrollback.iter().chain(self.lines.iter()).enumerate() {
            let text = row.to_plain_string();
            if re.is_match(&text) {
                results.push((idx, text));
            }
        }
        results
    }

    /// Extracts currently selected text if a selection is active.
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        Some(sel.extract_text(self.total_lines(), |idx| self.absolute_row(idx)))
    }
}

fn default_tab_stops(cols: usize) -> Vec<bool> {
    (0..cols).map(|c| c > 0 && c % 8 == 0).collect()
}
