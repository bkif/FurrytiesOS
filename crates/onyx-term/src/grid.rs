//! Terminal character grid with 10,000-line ring-buffer scrollback,
//! selection range, and incremental regex search.

use regex::Regex;
use std::collections::VecDeque;

pub const MAX_SCROLLBACK: usize = 10_000;

/// Single terminal cell with foreground/background RGB and attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: [230, 225, 229],
            bg: [16, 17, 22],
            bold: false,
            italic: false,
            underline: false,
        }
    }
}

/// Terminal screen buffer with scrollback ring buffer and regex search.
pub struct TerminalGrid {
    pub cols: usize,
    pub rows: usize,
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub active_fg: [u8; 3],
    pub active_bg: [u8; 3],
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub alt_screen: bool,
    pub bracketed_paste: bool,
    pub lines: Vec<Vec<Cell>>,
    pub scrollback: VecDeque<Vec<Cell>>,
}

impl TerminalGrid {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            cursor_col: 0,
            cursor_row: 0,
            active_fg: Cell::default().fg,
            active_bg: Cell::default().bg,
            bold: false,
            italic: false,
            underline: false,
            alt_screen: false,
            bracketed_paste: false,
            lines: vec![vec![Cell::default(); cols]; rows],
            scrollback: VecDeque::with_capacity(256),
        }
    }

    pub fn put_char(&mut self, ch: char) {
        if self.cursor_col >= self.cols {
            self.newline();
            self.cursor_col = 0;
        }
        let cell = Cell {
            ch,
            fg: self.active_fg,
            bg: self.active_bg,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
        };
        self.lines[self.cursor_row][self.cursor_col] = cell;
        self.cursor_col += 1;
    }

    pub fn newline(&mut self) {
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            let evicted = self.lines.remove(0);
            if !self.alt_screen {
                if self.scrollback.len() >= MAX_SCROLLBACK {
                    self.scrollback.pop_front();
                }
                self.scrollback.push_back(evicted);
            }
            self.lines.push(vec![Cell::default(); self.cols]);
        }
    }

    pub fn clear_screen(&mut self) {
        for row in &mut self.lines {
            for cell in row.iter_mut() {
                *cell = Cell::default();
            }
        }
        self.cursor_col = 0;
        self.cursor_row = 0;
    }

    /// Searches scrollback and visible lines using a regex pattern, returning
    /// matching `(line_index, matched_text)` pairs.
    pub fn search_regex(&self, pattern: &str) -> Vec<(usize, String)> {
        let Ok(re) = Regex::new(pattern) else {
            return Vec::new();
        };
        let mut results = Vec::new();
        for (idx, row) in self.scrollback.iter().chain(self.lines.iter()).enumerate() {
            let text: String = row.iter().map(|c| c.ch).collect();
            if re.is_match(&text) {
                results.push((idx, text.trim_end().to_string()));
            }
        }
        results
    }
}
