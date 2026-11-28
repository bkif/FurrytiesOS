//! Terminal text selection engine supporting Character, Word (smart delimiters),
//! Line, and Rectangular Block selection modes plus URL detection under cursor.

use crate::grid::buffer::GridRow;

/// Absolute coordinate `(abs_line, col)` where `abs_line = 0` is the oldest scrollback row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GridPoint {
    pub line: usize,
    pub col: usize,
}

/// Selection granularity mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Character,
    Word,
    Line,
    Block,
}

/// Active selection anchor and moving cursor endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: GridPoint,
    pub end: GridPoint,
    pub mode: SelectionMode,
}

impl Selection {
    pub fn start(point: GridPoint, mode: SelectionMode) -> Self {
        Self {
            anchor: point,
            end: point,
            mode,
        }
    }

    pub fn update(&mut self, point: GridPoint) {
        self.end = point;
    }

    /// Returns `(start, finish)` sorted in reading order.
    pub fn ordered(&self) -> (GridPoint, GridPoint) {
        if self.anchor <= self.end {
            (self.anchor, self.end)
        } else {
            (self.end, self.anchor)
        }
    }

    /// Checks whether cell `(line, col)` lies inside the current selection.
    pub fn contains(&self, line: usize, col: usize) -> bool {
        let (start, end) = self.ordered();
        if line < start.line || line > end.line {
            return false;
        }
        match self.mode {
            SelectionMode::Line => true,
            SelectionMode::Block => {
                let cmin = self.anchor.col.min(self.end.col);
                let cmax = self.anchor.col.max(self.end.col);
                col >= cmin && col <= cmax
            }
            SelectionMode::Character | SelectionMode::Word => {
                if start.line == end.line {
                    col >= start.col && col <= end.col
                } else if line == start.line {
                    col >= start.col
                } else if line == end.line {
                    col <= end.col
                } else {
                    true
                }
            }
        }
    }

    /// Extracts selected text across `all_rows` joining soft-wrapped rows seamlessly.
    pub fn extract_text<'a, F>(&self, total_rows: usize, get_row: F) -> String
    where
        F: Fn(usize) -> Option<&'a GridRow>,
    {
        if total_rows == 0 {
            return String::new();
        }
        let (start, end) = self.ordered();
        let last_line = end.line.min(total_rows - 1);
        let mut out = String::new();

        for line in start.line..=last_line {
            let Some(row) = get_row(line) else {
                continue;
            };
            let cols = row.cells.len();
            if cols == 0 {
                continue;
            }
            let (c0, c1) = match self.mode {
                SelectionMode::Line => (0, cols - 1),
                SelectionMode::Block => {
                    let cmin = self.anchor.col.min(self.end.col).min(cols - 1);
                    let cmax = self.anchor.col.max(self.end.col).min(cols - 1);
                    (cmin, cmax)
                }
                SelectionMode::Character | SelectionMode::Word => {
                    if start.line == end.line {
                        (start.col.min(cols - 1), end.col.min(cols - 1))
                    } else if line == start.line {
                        (start.col.min(cols - 1), cols - 1)
                    } else if line == end.line {
                        (0, end.col.min(cols - 1))
                    } else {
                        (0, cols - 1)
                    }
                }
            };

            let mut segment: String = row.cells[c0..=c1].iter().map(|c| c.ch).collect();
            if self.mode != SelectionMode::Block && !(row.wrapped && line < last_line) {
                segment = segment.trim_end_matches(' ').to_string();
            }
            out.push_str(&segment);
            if line < last_line && (self.mode == SelectionMode::Block || !row.wrapped) {
                out.push('\n');
            }
        }
        out
    }
}

/// Computes word boundaries around `col` inside `row` for double-click selection.
pub fn expand_word_bounds(row: &GridRow, col: usize) -> (usize, usize) {
    if row.cells.is_empty() {
        return (0, 0);
    }
    let idx = col.min(row.cells.len() - 1);
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '~');
    if !is_word(row.cells[idx].ch) {
        return (idx, idx);
    }
    let mut start = idx;
    while start > 0 && is_word(row.cells[start - 1].ch) {
        start -= 1;
    }
    let mut end = idx;
    while end + 1 < row.cells.len() && is_word(row.cells[end + 1].ch) {
        end += 1;
    }
    (start, end)
}

/// Detects an `http://`, `https://`, or `file://` URL spanning `col` on `row`.
pub fn detect_url_at(row: &GridRow, col: usize) -> Option<String> {
    let text: String = row.cells.iter().map(|c| c.ch).collect();
    if col >= text.chars().count() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let is_url_char = |c: char| !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']');
    if !is_url_char(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && is_url_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < chars.len() && is_url_char(chars[end + 1]) {
        end += 1;
    }
    let candidate: String = chars[start..=end].iter().collect();
    let cleaned = candidate.trim_end_matches(['.', ',', ';', ':']);
    if cleaned.starts_with("https://")
        || cleaned.starts_with("http://")
        || cleaned.starts_with("file://")
    {
        Some(cleaned.to_string())
    } else {
        None
    }
}
