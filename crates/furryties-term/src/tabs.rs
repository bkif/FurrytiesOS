//! Multi-tab terminal workspace controller managing per-tab split trees,
//! terminal panes (`AnsiProcessor`), working-directory inheritance, pane zoom,
//! and bell/activity badges.

use crate::ansi::AnsiProcessor;
use crate::config::TerminalConfig;
use crate::splits::{PaneDirection, SplitAxis, SplitDivider, SplitNode};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::Rect;
use std::collections::HashMap;

/// A single live terminal pane inside a tab.
pub struct TerminalPane {
    pub id: u64,
    pub processor: AnsiProcessor,
    pub has_unread_bell: bool,
    pub last_bell_seen: u64,
}

impl TerminalPane {
    pub fn new(id: u64, cols: usize, rows: usize, theme: &ThemeTokens) -> Self {
        let mut processor = AnsiProcessor::new(cols, rows);
        processor.grid.sync_theme(theme);
        Self {
            id,
            processor,
            has_unread_bell: false,
            last_bell_seen: 0,
        }
    }

    pub fn feed_bytes(&mut self, data: &[u8], is_focused: bool) {
        self.processor.advance(data);
        if self.processor.grid.bell_count > self.last_bell_seen {
            self.last_bell_seen = self.processor.grid.bell_count;
            if !is_focused {
                self.has_unread_bell = true;
            }
        }
    }

    pub fn clear_bell(&mut self) {
        self.has_unread_bell = false;
    }

    pub fn title(&self) -> &str {
        &self.processor.grid.title
    }

    pub fn working_dir(&self) -> Option<&str> {
        self.processor.grid.working_dir.as_deref()
    }
}

/// A single tab containing a binary split tree of one or more panes.
pub struct TerminalTab {
    pub id: u64,
    pub custom_title: Option<String>,
    pub split_root: SplitNode,
    pub panes: HashMap<u64, TerminalPane>,
    pub focused_pane: u64,
    pub zoomed_pane: Option<u64>,
}

impl TerminalTab {
    pub fn title(&self) -> String {
        if let Some(t) = &self.custom_title {
            return t.clone();
        }
        self.panes
            .get(&self.focused_pane)
            .map(|p| p.title().to_string())
            .unwrap_or_else(|| format!("Tab {}", self.id))
    }

    pub fn has_bell(&self) -> bool {
        self.panes.values().any(|p| p.has_unread_bell)
    }

    pub fn layout(&self, area: Rect, divider_px: f32) -> (Vec<(u64, Rect)>, Vec<SplitDivider>) {
        if let Some(zoomed) = self.zoomed_pane {
            if self.panes.contains_key(&zoomed) {
                return (vec![(zoomed, area)], Vec::new());
            }
        }
        let mut rects = Vec::new();
        let mut dividers = Vec::new();
        self.split_root
            .layout_with_dividers(area, divider_px, &mut rects, &mut dividers);
        (rects, dividers)
    }
}

/// Manages all tabs and panes across an `furryties-term` window.
pub struct TabManager {
    pub tabs: Vec<TerminalTab>,
    pub active_tab: usize,
    next_tab_id: u64,
    next_pane_id: u64,
    pub theme: ThemeTokens,
    pub config: TerminalConfig,
}

impl TabManager {
    pub fn new(config: TerminalConfig, theme: ThemeTokens, cols: usize, rows: usize) -> Self {
        let mut mgr = Self {
            tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 1,
            next_pane_id: 1,
            theme,
            config,
        };
        mgr.new_tab(cols, rows, None);
        mgr
    }

    pub fn new_tab(&mut self, cols: usize, rows: usize, inherit_cwd: Option<String>) -> u64 {
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;

        let mut pane = TerminalPane::new(pane_id, cols, rows, &self.theme);
        pane.processor.grid.working_dir = inherit_cwd;

        let mut panes = HashMap::new();
        panes.insert(pane_id, pane);

        self.tabs.push(TerminalTab {
            id: tab_id,
            custom_title: None,
            split_root: SplitNode::leaf(pane_id),
            panes,
            focused_pane: pane_id,
            zoomed_pane: None,
        });
        self.active_tab = self.tabs.len() - 1;
        tab_id
    }

    pub fn active_tab(&self) -> Option<&TerminalTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut TerminalTab> {
        self.tabs.get_mut(self.active_tab)
    }

    pub fn active_pane(&self) -> Option<&TerminalPane> {
        let tab = self.active_tab()?;
        tab.panes.get(&tab.focused_pane)
    }

    pub fn active_pane_mut(&mut self) -> Option<&mut TerminalPane> {
        let tab = self.active_tab_mut()?;
        let fid = tab.focused_pane;
        tab.panes.get_mut(&fid)
    }

    /// Splits the currently focused pane along `axis`, inheriting its working directory.
    pub fn split_focused(&mut self, axis: SplitAxis, cols: usize, rows: usize) -> Option<u64> {
        let new_pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let theme = self.theme.clone();
        let tab = self.active_tab_mut()?;
        let target = tab.focused_pane;
        let cwd = tab
            .panes
            .get(&target)
            .and_then(|p| p.working_dir().map(ToString::to_string));

        if !tab.split_root.split_pane(target, axis, new_pane_id) {
            return None;
        }
        let mut pane = TerminalPane::new(new_pane_id, cols, rows, &theme);
        pane.processor.grid.working_dir = cwd;
        tab.panes.insert(new_pane_id, pane);
        tab.focused_pane = new_pane_id;
        tab.zoomed_pane = None;
        Some(new_pane_id)
    }

    /// Closes the focused pane (or the entire tab if it was the last pane).
    /// Returns `true` if any tabs remain open.
    pub fn close_focused_pane(&mut self) -> bool {
        let Some(tab_idx) = (self.active_tab < self.tabs.len()).then_some(self.active_tab) else {
            return false;
        };
        let focused = self.tabs[tab_idx].focused_pane;
        let old_root = self.tabs[tab_idx].split_root.clone();
        if let Some(new_root) = old_root.remove_pane(focused) {
            let tab = &mut self.tabs[tab_idx];
            tab.split_root = new_root;
            tab.panes.remove(&focused);
            if tab.zoomed_pane == Some(focused) {
                tab.zoomed_pane = None;
            }
            let mut ids = Vec::new();
            tab.split_root.pane_ids(&mut ids);
            if let Some(&first) = ids.first() {
                tab.focused_pane = first;
            }
            true
        } else {
            self.tabs.remove(tab_idx);
            if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
                self.active_tab = self.tabs.len() - 1;
            }
            !self.tabs.is_empty()
        }
    }

    pub fn focus_direction(&mut self, area: Rect, dir: PaneDirection) -> Option<u64> {
        let tab = self.active_tab_mut()?;
        if tab.zoomed_pane.is_some() {
            return None;
        }
        let next = tab.split_root.neighbor(area, tab.focused_pane, dir)?;
        tab.focused_pane = next;
        if let Some(p) = tab.panes.get_mut(&next) {
            p.clear_bell();
        }
        Some(next)
    }

    pub fn toggle_zoom(&mut self) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if tab.zoomed_pane.is_some() {
            tab.zoomed_pane = None;
            false
        } else {
            tab.zoomed_pane = Some(tab.focused_pane);
            true
        }
    }

    pub fn select_tab(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active_tab = index;
            if let Some(p) = self.active_pane_mut() {
                p.clear_bell();
            }
            true
        } else {
            false
        }
    }

    pub fn sync_theme(&mut self, theme: ThemeTokens) {
        self.theme = theme.clone();
        for tab in &mut self.tabs {
            for pane in tab.panes.values_mut() {
                pane.processor.grid.sync_theme(&theme);
            }
        }
    }

    /// Resizes all panes in the active tab to match their computed pixel rectangles.
    pub fn resize_active_tab_panes(&mut self, viewport: Rect, divider_px: f32) {
        let (cell_w, cell_h) = self.config.cell_metrics();
        let pad = self.config.padding_px;
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let (rects, _) = tab.layout(viewport, divider_px);
        for (pid, rect) in rects {
            if let Some(pane) = tab.panes.get_mut(&pid) {
                let cols = (((rect.width - pad * 2.0).max(cell_w)) / cell_w).floor() as usize;
                let rows = (((rect.height - pad * 2.0).max(cell_h)) / cell_h).floor() as usize;
                pane.processor.grid.resize(cols.max(2), rows.max(1));
            }
        }
    }
}
