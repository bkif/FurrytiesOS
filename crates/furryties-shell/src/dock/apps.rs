//! Pinned dock application catalog, drag-to-reorder persistence, badge counts,
//! and FreeDesktop `Exec=` field-code sanitization.

use crate::dock::magnify::IconMotion;
use serde::{Deserialize, Serialize};

/// A pinned or ephemeral running application entry in the dock.
#[derive(Debug, Clone)]
pub struct DockAppEntry {
    pub app_id: String,
    pub label: String,
    pub exec: String,
    pub icon_name: String,
    pub pinned: bool,
    pub running_window_ids: Vec<u64>,
    pub focused: bool,
    pub urgent: bool,
    pub badge_count: u32,
    pub motion: IconMotion,
}

impl DockAppEntry {
    pub fn pinned(app_id: &str, label: &str, exec: &str) -> Self {
        Self {
            app_id: app_id.into(),
            label: label.into(),
            exec: sanitize_desktop_exec(exec),
            icon_name: app_id.into(),
            pinned: true,
            running_window_ids: Vec::new(),
            focused: false,
            urgent: false,
            badge_count: 0,
            motion: IconMotion::new(),
        }
    }

    pub fn ephemeral(app_id: &str, title: &str, window_id: u64) -> Self {
        Self {
            app_id: app_id.into(),
            label: title.into(),
            exec: app_id.into(),
            icon_name: app_id.into(),
            pinned: false,
            running_window_ids: vec![window_id],
            focused: false,
            urgent: false,
            badge_count: 0,
            motion: IconMotion::new(),
        }
    }

    pub fn is_running(&self) -> bool {
        !self.running_window_ids.is_empty()
    }

    pub fn launch_argv(&self) -> Vec<String> {
        self.exec
            .split_whitespace()
            .map(ToString::to_string)
            .collect()
    }
}

/// Serializable pinned-app config saved to `~/.config/furryties/dock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedAppSpec {
    pub app_id: String,
    pub label: String,
    pub exec: String,
}

/// Returns the default native FurrytiesOS dock pinned applications.
pub fn default_pinned_apps() -> Vec<DockAppEntry> {
    vec![
        DockAppEntry::pinned("furryties-term", "Terminal", "furryties-term"),
        DockAppEntry::pinned("furryties-files", "Files", "furryties-files"),
        DockAppEntry::pinned("furryties-code", "Code", "furryties-code"),
        DockAppEntry::pinned("furryties-monitor", "Monitor", "furryties-monitor"),
        DockAppEntry::pinned("furryties-pkg", "Packages", "furryties-pkg"),
        DockAppEntry::pinned("furryties-ai", "Furryties AI", "furryties-ai"),
        DockAppEntry::pinned("furryties-settings", "Settings", "furryties-settings"),
    ]
}

/// Strips FreeDesktop `.desktop` field codes (`%u`, `%U`, `%f`, `%F`, `%i`, `%c`, `%k`).
pub fn sanitize_desktop_exec(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|tok| !matches!(*tok, "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k" | "%d" | "%D"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reorders `entries` moving item at `from_idx` to `to_idx`. Returns `true` if moved.
pub fn reorder_entries(entries: &mut Vec<DockAppEntry>, from_idx: usize, to_idx: usize) -> bool {
    if from_idx >= entries.len() || to_idx >= entries.len() || from_idx == to_idx {
        return false;
    }
    let item = entries.remove(from_idx);
    entries.insert(to_idx, item);
    true
}
