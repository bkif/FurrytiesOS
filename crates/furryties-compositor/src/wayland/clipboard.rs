//! Wayland `wl_data_device` + `zwlr_data_control_v1` clipboard & primary selection
//! broker with MIME negotiation, bounded ring history, sensitive-item filtering,
//! and XWayland CLIPBOARD/PRIMARY synchronization metadata.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Target Wayland selection seat buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionKind {
    Clipboard,
    Primary,
}

/// A single clipboard offer holding one or more MIME representations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardOffer {
    pub id: u64,
    pub source_app: String,
    pub created_at: DateTime<Utc>,
    pub sensitive: bool,
    pub pinned: bool,
    /// Map of MIME type (e.g. `text/plain;charset=utf-8`, `image/png`) -> raw bytes.
    pub payloads: BTreeMap<String, Vec<u8>>,
}

impl ClipboardOffer {
    pub fn text_preview(&self, max_chars: usize) -> String {
        if self.sensitive {
            return "•••••••• (sensitive credential)".into();
        }
        if let Some(bytes) = self
            .payloads
            .get("text/plain;charset=utf-8")
            .or_else(|| self.payloads.get("text/plain"))
        {
            let text = String::from_utf8_lossy(bytes);
            let single_line = text.replace(['\r', '\n'], " ");
            let trimmed = single_line.trim();
            if trimmed.chars().count() > max_chars {
                let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
                out.push('…');
                return out;
            }
            return trimmed.to_string();
        }
        if let Some((mime, bytes)) = self.payloads.iter().next() {
            return format!("[{mime} · {} B]", bytes.len());
        }
        "[empty]".into()
    }

    pub fn mime_types(&self) -> Vec<String> {
        self.payloads.keys().cloned().collect()
    }

    pub fn total_bytes(&self) -> usize {
        self.payloads.values().map(Vec::len).sum()
    }
}

/// Wayland + XWayland clipboard broker with bounded deduplicated history.
#[derive(Debug, Clone)]
pub struct ClipboardBroker {
    clipboard: Option<ClipboardOffer>,
    primary: Option<ClipboardOffer>,
    history: VecDeque<ClipboardOffer>,
    max_history: usize,
    max_entry_bytes: usize,
    next_id: u64,
    xwayland_sync_seq: u64,
}

impl Default for ClipboardBroker {
    fn default() -> Self {
        Self::new(50, 8 * 1024 * 1024)
    }
}

impl ClipboardBroker {
    pub fn new(max_history: usize, max_entry_bytes: usize) -> Self {
        Self {
            clipboard: None,
            primary: None,
            history: VecDeque::with_capacity(max_history.min(256)),
            max_history: max_history.clamp(1, 500),
            max_entry_bytes: max_entry_bytes.max(1024),
            next_id: 1,
            xwayland_sync_seq: 0,
        }
    }

    /// Publishes a new UTF-8 text offer to `kind` (Clipboard or Primary).
    pub fn set_text(
        &mut self,
        kind: SelectionKind,
        source_app: impl Into<String>,
        text: impl Into<String>,
        sensitive: bool,
    ) -> Option<u64> {
        let mut payloads = BTreeMap::new();
        let bytes = text.into().into_bytes();
        payloads.insert("text/plain;charset=utf-8".into(), bytes.clone());
        payloads.insert("text/plain".into(), bytes);
        self.set_offer(kind, source_app, payloads, sensitive)
    }

    /// Publishes a multi-MIME offer; sensitive password-manager offers are never persisted to history.
    pub fn set_offer(
        &mut self,
        kind: SelectionKind,
        source_app: impl Into<String>,
        payloads: BTreeMap<String, Vec<u8>>,
        sensitive: bool,
    ) -> Option<u64> {
        let total_size: usize = payloads.values().map(Vec::len).sum();
        if total_size == 0 || total_size > self.max_entry_bytes {
            return None;
        }
        // Honor standard freedesktop `x-kde-passwordManagerHint` MIME marker.
        let is_sensitive = sensitive
            || payloads.contains_key("x-kde-passwordManagerHint")
            || payloads.contains_key("application/x-furryties-secret");

        let id = self.next_id;
        self.next_id += 1;
        let offer = ClipboardOffer {
            id,
            source_app: source_app.into(),
            created_at: Utc::now(),
            sensitive: is_sensitive,
            pinned: false,
            payloads,
        };

        match kind {
            SelectionKind::Clipboard => {
                if !is_sensitive {
                    self.push_history(offer.clone());
                }
                self.clipboard = Some(offer);
                self.xwayland_sync_seq += 1;
            }
            SelectionKind::Primary => {
                self.primary = Some(offer);
            }
        }
        Some(id)
    }

    fn push_history(&mut self, offer: ClipboardOffer) {
        // Deduplicate identical text content by moving the newer timestamp to the front.
        if let Some(new_txt) = offer.payloads.get("text/plain;charset=utf-8") {
            self.history
                .retain(|old| old.pinned || old.payloads.get("text/plain;charset=utf-8") != Some(new_txt));
        }
        self.history.push_front(offer);
        while self.history.len() > self.max_history {
            if let Some(idx) = self.history.iter().rposition(|e| !e.pinned) {
                self.history.remove(idx);
            } else {
                break;
            }
        }
    }

    /// Negotiates the best matching MIME payload from `kind` given client `preferred_mimes`.
    pub fn request_mime(&self, kind: SelectionKind, preferred_mimes: &[&str]) -> Option<(&str, &[u8])> {
        let offer = match kind {
            SelectionKind::Clipboard => self.clipboard.as_ref()?,
            SelectionKind::Primary => self.primary.as_ref()?,
        };
        for &mime in preferred_mimes {
            if let Some((key, bytes)) = offer.payloads.get_key_value(mime) {
                return Some((key.as_str(), bytes.as_slice()));
            }
        }
        offer
            .payloads
            .iter()
            .next()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    pub fn current(&self, kind: SelectionKind) -> Option<&ClipboardOffer> {
        match kind {
            SelectionKind::Clipboard => self.clipboard.as_ref(),
            SelectionKind::Primary => self.primary.as_ref(),
        }
    }

    pub fn history(&self) -> &VecDeque<ClipboardOffer> {
        &self.history
    }

    pub fn pin_history_entry(&mut self, id: u64, pinned: bool) -> bool {
        if let Some(item) = self.history.iter_mut().find(|e| e.id == id) {
            item.pinned = pinned;
            return true;
        }
        false
    }

    pub fn restore_from_history(&mut self, id: u64) -> bool {
        if let Some(item) = self.history.iter().find(|e| e.id == id).cloned() {
            self.clipboard = Some(item);
            self.xwayland_sync_seq += 1;
            return true;
        }
        false
    }

    pub fn clear_history(&mut self, keep_pinned: bool) {
        if keep_pinned {
            self.history.retain(|e| e.pinned);
        } else {
            self.history.clear();
        }
    }

    pub fn xwayland_sync_seq(&self) -> u64 {
        self.xwayland_sync_seq
    }
}
