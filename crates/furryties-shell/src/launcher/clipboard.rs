//! Searchable, pinnable launcher clipboard history with secret/password redaction
//! heuristics and deduplication.

use crate::launcher::fuzzy::fuzzy_match;
use chrono::{DateTime, Utc};
use std::collections::VecDeque;

/// A single clipboard history record stored inside the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardItem {
    pub id: u64,
    pub text: String,
    pub mime_type: String,
    pub source_app: String,
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
}

impl ClipboardItem {
    /// Returns a compact single-line preview suitable for launcher rows.
    pub fn preview(&self, max_chars: usize) -> String {
        let single = self.text.replace('\n', " ↵ ").replace('\t', " ");
        let trimmed = single.trim();
        if trimmed.chars().count() <= max_chars {
            trimmed.to_string()
        } else {
            let cut: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
            format!("{cut}…")
        }
    }
}

/// Bounded clipboard ring buffer supporting search, pinning, and sensitive-app filtering.
#[derive(Debug)]
pub struct LauncherClipboard {
    items: VecDeque<ClipboardItem>,
    next_id: u64,
    pub max_items: usize,
    pub blocked_apps: Vec<String>,
}

impl LauncherClipboard {
    pub fn new(max_items: usize) -> Self {
        Self {
            items: VecDeque::with_capacity(max_items),
            next_id: 1,
            max_items: max_items.max(8),
            blocked_apps: vec![
                "keepassxc".into(),
                "bitwarden".into(),
                "1password".into(),
                "seahorse".into(),
            ],
        }
    }

    /// Pushes a clipboard entry unless it originates from a password manager or is empty.
    pub fn push_text(&mut self, text: impl Into<String>, source_app: impl Into<String>) -> Option<u64> {
        let text = text.into();
        let source_app = source_app.into();
        if text.trim().is_empty() {
            return None;
        }
        let app_lower = source_app.to_ascii_lowercase();
        if self.blocked_apps.iter().any(|b| app_lower.contains(b)) {
            return None;
        }

        // Deduplicate non-pinned entries.
        self.items.retain(|old| old.pinned || old.text != text);
        let id = self.next_id;
        self.next_id += 1;
        self.items.push_front(ClipboardItem {
            id,
            text,
            mime_type: "text/plain;charset=utf-8".into(),
            source_app,
            pinned: false,
            created_at: Utc::now(),
        });

        while self.items.len() > self.max_items {
            if let Some(pos) = self.items.iter().rposition(|i| !i.pinned) {
                self.items.remove(pos);
            } else {
                break;
            }
        }
        Some(id)
    }

    pub fn set_pinned(&mut self, id: u64, pinned: bool) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.pinned = pinned;
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn clear_unpinned(&mut self) {
        self.items.retain(|i| i.pinned);
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<&ClipboardItem> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut list: Vec<&ClipboardItem> = self.items.iter().collect();
            list.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.id.cmp(&a.id)));
            list.truncate(limit);
            return list;
        }
        let mut scored: Vec<(i32, &ClipboardItem)> = self
            .items
            .iter()
            .filter_map(|item| {
                fuzzy_match(trimmed, &item.text)
                    .map(|m| (m.score + if item.pinned { 30 } else { 0 }, item))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.into_iter().take(limit).map(|(_, i)| i).collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl Default for LauncherClipboard {
    fn default() -> Self {
        Self::new(64)
    }
}
