//! 10,000-line ring-buffer scrollback history with viewport scroll offset,
//! OSC-133 prompt navigation, and memory compaction telemetry.

use crate::ansi::osc::PromptMarkKind;
use crate::grid::buffer::GridRow;
use std::collections::VecDeque;

pub const MAX_SCROLLBACK: usize = 10_000;

/// Ring-buffered scrollback history and viewport offset tracker.
#[derive(Debug, Clone)]
pub struct ScrollbackHistory {
    rows: VecDeque<GridRow>,
    pub max_lines: usize,
    /// Lines scrolled back above the live screen bottom (`0` = pinned to live bottom).
    pub viewport_offset: usize,
    pub total_evicted: u64,
}

impl ScrollbackHistory {
    pub fn new(max_lines: usize) -> Self {
        Self {
            rows: VecDeque::with_capacity(256),
            max_lines: max_lines.max(100),
            viewport_offset: 0,
            total_evicted: 0,
        }
    }

    pub fn push(&mut self, row: GridRow) {
        if self.rows.len() >= self.max_lines {
            self.rows.pop_front();
            self.total_evicted += 1;
        }
        self.rows.push_back(row);
        if self.viewport_offset > 0 {
            self.viewport_offset = (self.viewport_offset + 1).min(self.rows.len());
        }
    }

    pub fn pop_back(&mut self) -> Option<GridRow> {
        let popped = self.rows.pop_back();
        if self.viewport_offset > self.rows.len() {
            self.viewport_offset = self.rows.len();
        }
        popped
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.viewport_offset = 0;
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn get(&self, idx: usize) -> Option<&GridRow> {
        self.rows.get(idx)
    }

    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, GridRow> {
        self.rows.iter()
    }

    pub fn as_slices(&self) -> (&[GridRow], &[GridRow]) {
        self.rows.as_slices()
    }

    pub fn scroll_up(&mut self, delta: usize) {
        self.viewport_offset = self.viewport_offset.saturating_add(delta).min(self.rows.len());
    }

    pub fn scroll_down(&mut self, delta: usize) {
        self.viewport_offset = self.viewport_offset.saturating_sub(delta);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.viewport_offset = 0;
    }

    pub fn scroll_to_top(&mut self) {
        self.viewport_offset = self.rows.len();
    }

    /// Jumps viewport to the previous `OSC 133;A` shell prompt marker in scrollback.
    pub fn jump_prev_prompt(&mut self) -> Option<usize> {
        let current_top = self.rows.len().saturating_sub(self.viewport_offset);
        let found = (0..current_top)
            .rev()
            .find(|&idx| self.rows[idx].prompt_mark == Some(PromptMarkKind::PromptStart))?;
        self.viewport_offset = self.rows.len().saturating_sub(found);
        Some(found)
    }

    /// Jumps viewport to the next `OSC 133;A` shell prompt marker in scrollback.
    pub fn jump_next_prompt(&mut self) -> Option<usize> {
        let current_top = self.rows.len().saturating_sub(self.viewport_offset);
        let found = ((current_top + 1)..self.rows.len())
            .find(|&idx| self.rows[idx].prompt_mark == Some(PromptMarkKind::PromptStart))?;
        self.viewport_offset = self.rows.len().saturating_sub(found);
        Some(found)
    }

    pub fn replace_all(&mut self, new_rows: Vec<GridRow>) {
        self.rows.clear();
        let skip = new_rows.len().saturating_sub(self.max_lines);
        for row in new_rows.into_iter().skip(skip) {
            self.rows.push_back(row);
        }
        self.viewport_offset = self.viewport_offset.min(self.rows.len());
    }
}

impl Default for ScrollbackHistory {
    fn default() -> Self {
        Self::new(MAX_SCROLLBACK)
    }
}
