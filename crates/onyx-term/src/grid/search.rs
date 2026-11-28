//! Incremental regex and literal search across scrollback and visible terminal grid
//! with match spans, active-hit navigation, and case-sensitivity control.

use crate::grid::buffer::GridRow;
use regex::{Regex, RegexBuilder};

/// Single highlighted match span in absolute `(line, col_start..col_end)` coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub abs_line: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub line_text: String,
}

/// Interactive incremental search state for a terminal pane.
#[derive(Debug, Default, Clone)]
pub struct GridSearchState {
    pub active: bool,
    pub query: String,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub matches: Vec<SearchMatch>,
    pub focused_match: usize,
    pub error: Option<String>,
}

impl GridSearchState {
    pub fn new() -> Self {
        Self {
            use_regex: true,
            ..Self::default()
        }
    }

    /// Re-runs search across an iterator of `(abs_line, &GridRow)`.
    pub fn run<'a, I>(&mut self, query: &str, rows: I)
    where
        I: IntoIterator<Item = (usize, &'a GridRow)>,
    {
        self.query = query.to_string();
        self.matches.clear();
        self.focused_match = 0;
        self.error = None;

        if query.is_empty() {
            return;
        }

        let pattern = if self.use_regex {
            query.to_string()
        } else {
            regex::escape(query)
        };

        let re: Regex = match RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };

        for (abs_line, row) in rows {
            let line_text = row.to_plain_string();
            if line_text.is_empty() {
                continue;
            }
            for m in re.find_iter(&line_text) {
                let start_col = line_text[..m.start()].chars().count();
                let end_col = line_text[..m.end()].chars().count();
                self.matches.push(SearchMatch {
                    abs_line,
                    start_col,
                    end_col: end_col.max(start_col + 1),
                    line_text: line_text.clone(),
                });
            }
        }
    }

    pub fn next_match(&mut self) -> Option<&SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }
        self.focused_match = (self.focused_match + 1) % self.matches.len();
        self.matches.get(self.focused_match)
    }

    pub fn prev_match(&mut self) -> Option<&SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }
        self.focused_match = if self.focused_match == 0 {
            self.matches.len() - 1
        } else {
            self.focused_match - 1
        };
        self.matches.get(self.focused_match)
    }

    pub fn current(&self) -> Option<&SearchMatch> {
        self.matches.get(self.focused_match)
    }
}
