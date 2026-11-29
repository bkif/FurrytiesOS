//! Synchronizes live compositor `WorkspaceSnapshot` windows into dock app entries,
//! maintaining per-app window grouping and round-robin focus cycling.

use crate::dock::apps::DockAppEntry;
use furryties_ipc::types::{WindowInfo, WorkspaceSnapshot};
use std::collections::HashMap;

/// Grouped preview metadata for an application's currently open windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindowGroup {
    pub app_id: String,
    pub windows: Vec<WindowInfo>,
}

/// Synchronizes compositor windows into the dock's `entries` list, keeping pinned
/// apps intact and adding/pruning ephemeral running apps automatically.
pub fn sync_running_windows(entries: &mut Vec<DockAppEntry>, workspaces: &[WorkspaceSnapshot]) {
    let mut grouped: HashMap<String, Vec<&WindowInfo>> = HashMap::new();
    for ws in workspaces {
        for win in &ws.windows {
            grouped
                .entry(win.app_id.to_ascii_lowercase())
                .or_default()
                .push(win);
        }
    }

    for entry in entries.iter_mut() {
        let key = entry.app_id.to_ascii_lowercase();
        if let Some(wins) = grouped.remove(&key) {
            entry.running_window_ids = wins.iter().map(|w| w.id).collect();
            entry.focused = wins.iter().any(|w| w.focused);
        } else {
            entry.running_window_ids.clear();
            entry.focused = false;
        }
    }

    // Remove ephemeral entries that no longer have running windows.
    entries.retain(|e| e.pinned || e.is_running());

    // Append newly discovered unpinned running apps in deterministic order.
    let mut remaining: Vec<(String, Vec<&WindowInfo>)> = grouped.into_iter().collect();
    remaining.sort_by(|a, b| a.0.cmp(&b.0));

    for (_, wins) in remaining {
        if let Some(first) = wins.first() {
            let mut ephem = DockAppEntry::ephemeral(&first.app_id, &first.title, first.id);
            ephem.running_window_ids = wins.iter().map(|w| w.id).collect();
            ephem.focused = wins.iter().any(|w| w.focused);
            entries.push(ephem);
        }
    }
}

/// Picks the next window ID to focus when the user clicks a running dock icon.
pub fn next_focus_target(entry: &DockAppEntry, current_focused_window: Option<u64>) -> Option<u64> {
    if entry.running_window_ids.is_empty() {
        return None;
    }
    if let Some(cur) = current_focused_window {
        if let Some(pos) = entry.running_window_ids.iter().position(|&id| id == cur) {
            return Some(entry.running_window_ids[(pos + 1) % entry.running_window_ids.len()]);
        }
    }
    entry.running_window_ids.first().copied()
}

/// Collects preview window groups for all running apps.
pub fn build_window_groups(workspaces: &[WorkspaceSnapshot]) -> Vec<AppWindowGroup> {
    let mut map: HashMap<String, Vec<WindowInfo>> = HashMap::new();
    for ws in workspaces {
        for win in &ws.windows {
            map.entry(win.app_id.clone()).or_default().push(win.clone());
        }
    }
    let mut groups: Vec<AppWindowGroup> = map
        .into_iter()
        .map(|(app_id, windows)| AppWindowGroup { app_id, windows })
        .collect();
    groups.sort_by(|a, b| a.app_id.cmp(&b.app_id));
    groups
}
