//! Multi-cursor selection manager, UTF-8 word/line motions, bracket matching,
//! and language-aware auto-indentation.

use crate::buffer::history::{EditGroup, TextEdit};
use crate::buffer::rope::TextBuffer;
use serde::{Deserialize, Serialize};

/// Directed byte selection (`anchor` = start of drag, `head` = caret position).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
    /// Preferred visual column preserved during vertical up/down moves.
    pub preferred_col: Option<usize>,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
            preferred_col: None,
        }
    }

    pub fn range(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            preferred_col: None,
        }
    }

    pub fn start(self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    pub fn overlaps_or_touches(self, other: Self) -> bool {
        if self.is_empty() && other.is_empty() {
            self.head == other.head
        } else {
            self.start() <= other.end() && other.start() <= self.end()
        }
    }
}

/// Cursor motion primitives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
}

/// Normalized, non-overlapping set of 1+ active selections/cursors.
#[derive(Debug, Clone)]
pub struct CursorSet {
    selections: Vec<Selection>,
    primary_idx: usize,
}

impl CursorSet {
    pub fn single(pos: usize) -> Self {
        Self {
            selections: vec![Selection::caret(pos)],
            primary_idx: 0,
        }
    }

    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    pub fn primary(&self) -> Selection {
        self.selections[self.primary_idx.min(self.selections.len() - 1)]
    }

    pub fn positions(&self) -> Vec<usize> {
        self.selections.iter().map(|s| s.head).collect()
    }

    pub fn restore_positions(&mut self, positions: &[usize], buf: &TextBuffer) {
        if positions.is_empty() {
            self.selections = vec![Selection::caret(0)];
            self.primary_idx = 0;
            return;
        }
        self.selections = positions
            .iter()
            .map(|&p| Selection::caret(buf.clamp_char_boundary(p)))
            .collect();
        self.normalize();
    }

    pub fn add_cursor(&mut self, pos: usize, buf: &TextBuffer) {
        let clamped = buf.clamp_char_boundary(pos);
        self.selections.push(Selection::caret(clamped));
        self.primary_idx = self.selections.len() - 1;
        self.normalize();
    }

    pub fn collapse_to_primary(&mut self) {
        let p = self.primary();
        self.selections = vec![Selection::caret(p.head)];
        self.primary_idx = 0;
    }

    /// Moves all active cursors according to `motion` (extending selection if `extend`).
    pub fn move_all(&mut self, motion: Motion, extend: bool, buf: &TextBuffer) {
        for sel in &mut self.selections {
            let new_head = compute_motion(sel, motion, buf);
            sel.head = new_head;
            if !extend {
                sel.anchor = new_head;
            }
            if !matches!(motion, Motion::Up | Motion::Down) {
                sel.preferred_col = None;
            }
        }
        self.normalize();
    }

    /// Inserts `text` at every active cursor in reverse offset order so offsets stay valid.
    pub fn insert_text(&mut self, buf: &mut TextBuffer, text: &str) -> EditGroup {
        let cursors_before = self.positions();
        self.normalize();
        let mut edits = Vec::with_capacity(self.selections.len());

        // Apply from last to first to preserve earlier byte offsets
        for sel in self.selections.iter().rev() {
            let start = sel.start();
            let end = sel.end();
            let old_text = buf.replace(start, end, text);
            edits.push(TextEdit {
                start,
                old_text,
                new_text: text.to_string(),
            });
        }
        edits.reverse();

        // Advance each selection by cumulative net byte delta
        let mut delta: isize = 0;
        for (sel, edit) in self.selections.iter_mut().zip(edits.iter()) {
            let new_pos = (edit.start as isize + delta + edit.new_text.len() as isize).max(0) as usize;
            let edit_delta = edit.new_text.len() as isize - edit.old_text.len() as isize;
            delta += edit_delta;
            sel.anchor = new_pos;
            sel.head = new_pos;
            sel.preferred_col = None;
        }
        self.normalize();

        EditGroup {
            label: "insert".into(),
            edits,
            cursors_before,
            cursors_after: self.positions(),
        }
    }

    /// Deletes active selection(s) or one UTF-8 character before each empty caret.
    pub fn backspace(&mut self, buf: &mut TextBuffer) -> Option<EditGroup> {
        let cursors_before = self.positions();
        self.normalize();
        let mut ranges = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            if !sel.is_empty() {
                ranges.push((sel.start(), sel.end()));
            } else if sel.head > 0 {
                let prev = buf.prev_char_boundary(sel.head);
                ranges.push((prev, sel.head));
            }
        }
        if ranges.is_empty() {
            return None;
        }

        let mut edits = Vec::with_capacity(ranges.len());
        for &(s, e) in ranges.iter().rev() {
            let old_text = buf.delete(s, e);
            edits.push(TextEdit {
                start: s,
                old_text,
                new_text: String::new(),
            });
        }
        edits.reverse();

        let mut delta: isize = 0;
        let mut new_sels = Vec::with_capacity(edits.len());
        for edit in &edits {
            let pos = (edit.start as isize + delta).max(0) as usize;
            delta -= edit.old_text.len() as isize;
            new_sels.push(Selection::caret(pos));
        }
        self.selections = new_sels;
        self.normalize();

        Some(EditGroup {
            label: "backspace".into(),
            edits,
            cursors_before,
            cursors_after: self.positions(),
        })
    }

    /// Inserts a newline plus auto-indentation matching the current line (and extra indent after `{`, `:`, `[`, `(`).
    pub fn insert_newline_auto_indent(&mut self, buf: &mut TextBuffer, indent_width: usize) -> EditGroup {
        let primary = self.primary();
        let (line_idx, _) = buf.byte_to_line_col(primary.start());
        let line_text = buf.line(line_idx).unwrap_or_default();
        let indent = compute_auto_indent(&line_text, indent_width);
        let nl = format!("{}{indent}", buf.line_ending.as_str());
        self.insert_text(buf, &nl)
    }

    fn normalize(&mut self) {
        if self.selections.is_empty() {
            self.selections.push(Selection::caret(0));
            self.primary_idx = 0;
            return;
        }
        let primary = self.selections[self.primary_idx.min(self.selections.len() - 1)];
        self.selections
            .sort_by_key(|s| (s.start(), s.end()));

        let mut merged: Vec<Selection> = Vec::with_capacity(self.selections.len());
        for sel in self.selections.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.overlaps_or_touches(sel) {
                    let s = last.start().min(sel.start());
                    let e = last.end().max(sel.end());
                    *last = if sel.head >= sel.anchor {
                        Selection::range(s, e)
                    } else {
                        Selection::range(e, s)
                    };
                    continue;
                }
            }
            merged.push(sel);
        }
        self.primary_idx = merged
            .iter()
            .position(|s| s.overlaps_or_touches(primary))
            .unwrap_or(merged.len() - 1);
        self.selections = merged;
    }
}

impl Default for CursorSet {
    fn default() -> Self {
        Self::single(0)
    }
}

fn compute_motion(sel: &mut Selection, motion: Motion, buf: &TextBuffer) -> usize {
    match motion {
        Motion::Left => buf.prev_char_boundary(sel.head),
        Motion::Right => buf.next_char_boundary(sel.head),
        Motion::Up => {
            let (line, col) = buf.byte_to_line_col(sel.head);
            let target_col = *sel.preferred_col.get_or_insert(col);
            if line == 0 {
                0
            } else {
                buf.line_col_to_byte(line - 1, target_col)
            }
        }
        Motion::Down => {
            let (line, col) = buf.byte_to_line_col(sel.head);
            let target_col = *sel.preferred_col.get_or_insert(col);
            if line + 1 >= buf.len_lines() {
                buf.len_bytes()
            } else {
                buf.line_col_to_byte(line + 1, target_col)
            }
        }
        Motion::LineStart => {
            let (line, _) = buf.byte_to_line_col(sel.head);
            buf.line_to_byte(line)
        }
        Motion::LineEnd => {
            let (line, _) = buf.byte_to_line_col(sel.head);
            buf.line_end_byte(line)
        }
        Motion::DocumentStart => 0,
        Motion::DocumentEnd => buf.len_bytes(),
        Motion::WordLeft => move_word_left(buf, sel.head),
        Motion::WordRight => move_word_right(buf, sel.head),
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn move_word_left(buf: &TextBuffer, pos: usize) -> usize {
    let text = buf.slice(0, pos);
    let mut chars: Vec<(usize, char)> = text.char_indices().collect();
    while let Some(&(_, c)) = chars.last() {
        if c.is_whitespace() {
            chars.pop();
        } else {
            break;
        }
    }
    let target_word = chars.last().map(|&(_, c)| is_word_char(c)).unwrap_or(false);
    while let Some(&(idx, c)) = chars.last() {
        if is_word_char(c) == target_word && !c.is_whitespace() {
            chars.pop();
            if chars.is_empty() {
                return idx;
            }
        } else {
            return idx + c.len_utf8();
        }
    }
    0
}

fn move_word_right(buf: &TextBuffer, pos: usize) -> usize {
    let text = buf.slice(pos, buf.len_bytes());
    let mut it = text.char_indices().peekable();
    let Some(&(_, first)) = it.peek() else {
        return pos;
    };
    let first_word = is_word_char(first);
    if !first.is_whitespace() {
        while let Some(&(_, c)) = it.peek() {
            if is_word_char(c) == first_word && !c.is_whitespace() {
                it.next();
            } else {
                break;
            }
        }
    }
    while let Some(&(_, c)) = it.peek() {
        if c.is_whitespace() {
            it.next();
        } else {
            break;
        }
    }
    it.peek().map(|&(idx, _)| pos + idx).unwrap_or(buf.len_bytes())
}

/// Computes leading indentation for a newly inserted line following `prev_line`.
pub fn compute_auto_indent(prev_line: &str, indent_width: usize) -> String {
    let base: String = prev_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let trimmed = prev_line.trim_end();
    let opens_block = trimmed.ends_with('{')
        || trimmed.ends_with('(')
        || trimmed.ends_with('[')
        || trimmed.ends_with(':');
    if opens_block {
        format!("{base}{}", " ".repeat(indent_width))
    } else {
        base
    }
}

/// Finds the matching delimiter byte offset for `()`, `[]`, or `{}` at `byte_pos`.
pub fn find_matching_bracket(buf: &TextBuffer, byte_pos: usize) -> Option<usize> {
    let text = buf.to_string_content();
    let bytes = text.as_bytes();
    let pos = byte_pos.min(bytes.len().saturating_sub(1));
    let ch = *bytes.get(pos)? as char;

    let (open, close, forward) = match ch {
        '(' => ('(', ')', true),
        '[' => ('[', ']', true),
        '{' => ('{', '}', true),
        ')' => ('(', ')', false),
        ']' => ('[', ']', false),
        '}' => ('{', '}', false),
        _ => return None,
    };

    let mut depth = 0i32;
    if forward {
        for (idx, c) in text[pos..].char_indices() {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(pos + idx);
                }
            }
        }
    } else {
        for (idx, c) in text[..=pos].char_indices().rev() {
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
        }
    }
    None
}
