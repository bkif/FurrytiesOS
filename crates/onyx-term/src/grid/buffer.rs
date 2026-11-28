//! Core terminal cell, soft-wrap row metadata, saved cursor snapshots, OSC-8
//! hyperlink table, and OSC-133 prompt mark records.

use crate::ansi::osc::PromptMarkKind;
use crate::ansi::sgr::{CellFlags, SgrState, UnderlineStyle};

/// Single terminal character cell with resolved RGB colors, SGR flags,
/// underline style, and optional OSC-8 hyperlink ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub underline_rgb: Option<[u8; 3]>,
    pub flags: CellFlags,
    pub underline: UnderlineStyle,
    pub hyperlink_id: u32,
}

impl Cell {
    pub fn bold(&self) -> bool {
        self.flags.contains(CellFlags::BOLD)
    }

    pub fn italic(&self) -> bool {
        self.flags.contains(CellFlags::ITALIC)
    }

    pub fn is_blank(&self) -> bool {
        self.ch == ' '
            && self.underline == UnderlineStyle::None
            && self.flags.0 == 0
            && self.hyperlink_id == 0
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: [230, 225, 229],
            bg: [16, 17, 22],
            underline_rgb: None,
            flags: CellFlags::default(),
            underline: UnderlineStyle::None,
            hyperlink_id: 0,
        }
    }
}

/// A single row in the terminal grid with soft-wrap and dirty-tracking metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridRow {
    pub cells: Vec<Cell>,
    /// True if this row wrapped automatically onto the next row (soft wrap).
    pub wrapped: bool,
    /// True if this row changed since the last GPU vertex upload.
    pub dirty: bool,
    /// Optional OSC-133 semantic prompt mark recorded on this row.
    pub prompt_mark: Option<PromptMarkKind>,
}

impl GridRow {
    pub fn blank(cols: usize, template: Cell) -> Self {
        Self {
            cells: vec![template; cols.max(1)],
            wrapped: false,
            dirty: true,
            prompt_mark: None,
        }
    }

    pub fn to_plain_string(&self) -> String {
        let mut s = String::with_capacity(self.cells.len());
        for c in &self.cells {
            if !c.flags.contains(CellFlags::WIDE_SPACER) {
                s.push(c.ch);
            }
        }
        s.trim_end_matches(' ').to_string()
    }

    pub fn content_len(&self) -> usize {
        self.cells
            .iter()
            .rposition(|c| c.ch != ' ' || c.flags.contains(CellFlags::WIDE_SPACER))
            .map(|i| i + 1)
            .unwrap_or(0)
    }
}

/// Saved cursor state for `DECSC`/`DECRC` (`ESC 7` / `ESC 8`) and alt-screen swaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedCursor {
    pub col: usize,
    pub row: usize,
    pub sgr: SgrState,
    pub origin_mode: bool,
    pub pending_wrap: bool,
}

/// Registered OSC-8 hyperlink destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperlinkEntry {
    pub id: u32,
    pub user_id: Option<String>,
    pub uri: String,
}

/// Deduplicated table of OSC-8 hyperlinks referenced by `Cell::hyperlink_id`.
#[derive(Debug, Default, Clone)]
pub struct HyperlinkTable {
    entries: Vec<HyperlinkEntry>,
    next_id: u32,
}

impl HyperlinkTable {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
        }
    }

    pub fn intern(&mut self, user_id: Option<String>, uri: String) -> u32 {
        if let Some(existing) = self
            .entries
            .iter()
            .find(|e| e.uri == uri && e.user_id == user_id)
        {
            return existing.id;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        if self.entries.len() >= 1024 {
            self.entries.remove(0);
        }
        self.entries.push(HyperlinkEntry { id, user_id, uri });
        id
    }

    pub fn get(&self, id: u32) -> Option<&HyperlinkEntry> {
        if id == 0 {
            return None;
        }
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
