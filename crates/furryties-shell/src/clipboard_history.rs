//! Ring-buffered 100-entry clipboard history manager for `furryties-shell`.
//!
//! Tracks text snippets and image metadata, deduplicates identical entries using
//! fast 64-bit FNV-1a fingerprinting, protects pinned entries from ring-buffer
//! eviction, provides fuzzy subsequence filtering, and emits paste-on-select events.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use uuid::Uuid;

/// Default maximum capacity of the clipboard history ring buffer.
pub const DEFAULT_CLIPBOARD_CAPACITY: usize = 100;

/// Content stored in a single clipboard history entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardPayload {
    Text(String),
    ImageMeta {
        mime: String,
        width: u32,
        height: u32,
        byte_len: usize,
        content_hash: u64,
    },
}

impl ClipboardPayload {
    /// Produces a compact single-line preview label suitable for Liquid Glass list rows.
    pub fn preview_label(&self, max_chars: usize) -> String {
        match self {
            Self::Text(s) => {
                let single_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
                if single_line.chars().count() <= max_chars {
                    single_line
                } else {
                    let truncated: String = single_line
                        .chars()
                        .take(max_chars.saturating_sub(1))
                        .collect();
                    format!("{truncated}…")
                }
            }
            Self::ImageMeta {
                mime,
                width,
                height,
                byte_len,
                ..
            } => format!(
                "[Image {width}x{height} {mime}, {:.1} KiB]",
                *byte_len as f64 / 1024.0
            ),
        }
    }

    fn dedup_key(&self) -> u64 {
        match self {
            Self::Text(s) => fnv1a_64(s.as_bytes()),
            Self::ImageMeta { content_hash, .. } => *content_hash ^ 0xA5A5_5A5A_1234_5678,
        }
    }

    fn searchable_text(&self) -> String {
        match self {
            Self::Text(s) => s.clone(),
            Self::ImageMeta {
                mime,
                width,
                height,
                ..
            } => format!("image {mime} {width}x{height}"),
        }
    }
}

/// One entry recorded in [`ClipboardHistory`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub id: Uuid,
    pub payload: ClipboardPayload,
    pub source_app: String,
    pub captured_at: DateTime<Utc>,
    pub pinned: bool,
}

/// Action returned when the user selects an entry to paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteDispatch {
    pub entry_id: Uuid,
    pub payload: ClipboardPayload,
}

/// Ring-buffered clipboard history with deduplication, pinning, and fuzzy filtering.
#[derive(Debug, Clone)]
pub struct ClipboardHistory {
    pub capacity: usize,
    pub visible: bool,
    pub query: String,
    entries: VecDeque<ClipboardEntry>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_CLIPBOARD_CAPACITY)
    }
}

impl ClipboardHistory {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            visible: false,
            query: String::new(),
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &VecDeque<ClipboardEntry> {
        &self.entries
    }

    /// Inserts a text snippet, deduplicating against existing entries and promoting it to top.
    pub fn push_text(
        &mut self,
        text: impl Into<String>,
        source_app: impl Into<String>,
    ) -> Option<Uuid> {
        let s = text.into();
        if s.trim().is_empty() {
            return None;
        }
        Some(self.push_payload(ClipboardPayload::Text(s), source_app.into()))
    }

    /// Inserts an image metadata record, computing a fast FNV-1a fingerprint over raw bytes.
    pub fn push_image_meta(
        &mut self,
        mime: impl Into<String>,
        width: u32,
        height: u32,
        bytes: &[u8],
        source_app: impl Into<String>,
    ) -> Uuid {
        let payload = ClipboardPayload::ImageMeta {
            mime: mime.into(),
            width,
            height,
            byte_len: bytes.len(),
            content_hash: fnv1a_64(bytes),
        };
        self.push_payload(payload, source_app.into())
    }

    fn push_payload(&mut self, payload: ClipboardPayload, source_app: String) -> Uuid {
        let key = payload.dedup_key();
        let mut preserved_pin = false;
        let mut existing_id = None;

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.payload.dedup_key() == key)
        {
            if let Some(prev) = self.entries.remove(pos) {
                preserved_pin = prev.pinned;
                existing_id = Some(prev.id);
            }
        }

        let id = existing_id.unwrap_or_else(Uuid::new_v4);
        self.entries.push_front(ClipboardEntry {
            id,
            payload,
            source_app,
            captured_at: Utc::now(),
            pinned: preserved_pin,
        });

        self.enforce_capacity();
        id
    }

    fn enforce_capacity(&mut self) {
        while self.entries.len() > self.capacity {
            if let Some(pos) = self.entries.iter().rposition(|e| !e.pinned) {
                self.entries.remove(pos);
            } else {
                self.entries.pop_back();
            }
        }
    }

    /// Toggles pin status on an entry so it survives ring-buffer eviction.
    pub fn toggle_pin(&mut self, id: Uuid) -> Option<bool> {
        let entry = self.entries.iter_mut().find(|e| e.id == id)?;
        entry.pinned = !entry.pinned;
        Some(entry.pinned)
    }

    pub fn remove(&mut self, id: Uuid) -> bool {
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            self.entries.remove(pos);
            return true;
        }
        false
    }

    /// Clears all non-pinned entries while keeping pinned favorites intact.
    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
    }

    /// Selects an entry for immediate paste, promoting it to the front and closing the popup.
    pub fn select_for_paste(&mut self, id: Uuid) -> Option<PasteDispatch> {
        let pos = self.entries.iter().position(|e| e.id == id)?;
        let mut entry = self.entries.remove(pos)?;
        entry.captured_at = Utc::now();
        let dispatch = PasteDispatch {
            entry_id: entry.id,
            payload: entry.payload.clone(),
        };
        self.entries.push_front(entry);
        self.visible = false;
        Some(dispatch)
    }

    /// Returns entries matching `query` via fuzzy subsequence scoring, with pinned items first.
    pub fn search(&self, query: &str) -> Vec<&ClipboardEntry> {
        let q = query.trim();
        let mut scored: Vec<(bool, i32, usize, &ClipboardEntry)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| {
                if q.is_empty() {
                    return Some((entry.pinned, 0, idx, entry));
                }
                let hay = format!("{} {}", entry.payload.searchable_text(), entry.source_app);
                fuzzy_subsequence_score(q, &hay).map(|score| (entry.pinned, score, idx, entry))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
        scored.into_iter().map(|(_, _, _, e)| e).collect()
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fuzzy_subsequence_score(query: &str, haystack: &str) -> Option<i32> {
    let q_chars: Vec<char> = query.to_ascii_lowercase().chars().collect();
    if q_chars.is_empty() {
        return Some(0);
    }
    let h_chars: Vec<char> = haystack.to_ascii_lowercase().chars().collect();
    let mut qi = 0usize;
    let mut score = 0i32;
    let mut streak = 0i32;

    for (hi, &hc) in h_chars.iter().enumerate() {
        if qi < q_chars.len() && hc == q_chars[qi] {
            streak += 1;
            score += 10 + streak * 4;
            if hi == 0 || h_chars[hi - 1].is_whitespace() || h_chars[hi - 1] == '/' {
                score += 8;
            }
            qi += 1;
            if qi == q_chars.len() {
                break;
            }
        } else {
            streak = 0;
        }
    }

    if qi == q_chars.len() {
        Some(score - (h_chars.len() as i32 / 16))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_deduplicates_and_protects_pinned_entries() {
        let mut hist = ClipboardHistory::with_capacity(3);
        let id1 = hist.push_text("alpha snippet", "furryties-term").unwrap();
        let _id2 = hist.push_text("beta snippet", "furryties-code").unwrap();
        assert_eq!(hist.toggle_pin(id1), Some(true));

        let _id3 = hist.push_text("gamma snippet", "furryties-code").unwrap();
        let _id4 = hist.push_text("delta snippet", "furryties-files").unwrap();

        assert_eq!(hist.len(), 3);
        assert!(hist.entries().iter().any(|e| e.id == id1 && e.pinned));
        assert!(!hist
            .entries()
            .iter()
            .any(|e| matches!(&e.payload, ClipboardPayload::Text(s) if s == "beta snippet")));

        let dup_id = hist.push_text("alpha snippet", "furryties-term").unwrap();
        assert_eq!(dup_id, id1);
        assert_eq!(hist.entries().front().unwrap().id, id1);
        assert!(hist.entries().front().unwrap().pinned);
    }

    #[test]
    fn fuzzy_search_and_paste_dispatch_work() {
        let mut hist = ClipboardHistory::default();
        hist.visible = true;
        let cargo_id = hist
            .push_text("cargo build --release --workspace", "furryties-term")
            .unwrap();
        hist.push_image_meta("image/png", 1920, 1080, &[1, 2, 3, 4], "screenshot");

        let hits = hist.search("cbw");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, cargo_id);

        let img_hits = hist.search("1920x1080");
        assert_eq!(img_hits.len(), 1);

        let paste = hist.select_for_paste(cargo_id).unwrap();
        assert_eq!(paste.entry_id, cargo_id);
        assert!(!hist.visible);
        assert_eq!(hist.entries().front().unwrap().id, cargo_id);
    }
}
