//! Accessibility tree (`A11yTree`), AT-SPI2 / AccessKit-ready semantic nodes,
//! live-region announcements, focus-ring navigation, and reduced-motion /
//! high-contrast system preferences.

use crate::math::Rect;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// Semantic accessibility role aligned with ARIA 1.2 / AT-SPI2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum A11yRole {
    Window,
    Panel,
    Dialog,
    Button,
    ToggleSwitch,
    Checkbox,
    Slider,
    TextInput,
    Label,
    TabList,
    Tab,
    Menu,
    MenuItem,
    Tree,
    TreeItem,
    List,
    ListItem,
    ProgressBar,
    Tooltip,
    Status,
    Alert,
    Chart,
}

/// ARIA live-region announcement politeness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LivePoliteness {
    #[default]
    Off,
    Polite,
    Assertive,
}

/// Accessibility state flags attached to a widget node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct A11yState {
    pub focused: bool,
    pub disabled: bool,
    pub expanded: Option<bool>,
    pub checked: Option<bool>,
    pub selected: bool,
    pub busy: bool,
    pub value_now: Option<f32>,
    pub value_min: Option<f32>,
    pub value_max: Option<f32>,
    pub value_text: Option<String>,
}

/// Single semantic node in the [`A11yTree`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct A11yNode {
    pub id: u64,
    pub parent: Option<u64>,
    pub role: A11yRole,
    pub name: String,
    pub description: Option<String>,
    pub bounds: Rect,
    pub state: A11yState,
    pub focusable: bool,
    pub tab_index: i32,
    pub live: LivePoliteness,
    pub children: Vec<u64>,
}

/// Incremental diff emitted between frames for AT-SPI2 / screen reader bridges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct A11yTreeUpdate {
    pub added_or_updated: Vec<A11yNode>,
    pub removed_ids: Vec<u64>,
    pub focus_id: Option<u64>,
    pub announcements: Vec<(LivePoliteness, String)>,
}

/// Global user accessibility policy honored by `furryties-ui` widgets and animations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct A11yPreferences {
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub focus_ring_width: f32,
    pub text_scale: f32,
    pub screen_reader_active: bool,
}

impl Default for A11yPreferences {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            high_contrast: false,
            focus_ring_width: 2.5,
            text_scale: 1.0,
            screen_reader_active: false,
        }
    }
}

/// Retained accessibility tree managing semantic diffing, focus traversal, and live alerts.
#[derive(Debug, Default)]
pub struct A11yTree {
    nodes: HashMap<u64, A11yNode>,
    prev_snapshot: HashMap<u64, A11yNode>,
    root_id: Option<u64>,
    focus_id: Option<u64>,
    focus_trap_root: Option<u64>,
    announcements: VecDeque<(LivePoliteness, String)>,
    pub preferences: A11yPreferences,
}

impl A11yTree {
    pub fn new(preferences: A11yPreferences) -> Self {
        Self {
            preferences,
            ..Self::default()
        }
    }

    pub fn clear_frame(&mut self) {
        self.nodes.clear();
        self.root_id = None;
    }

    pub fn insert_node(&mut self, node: A11yNode) {
        if node.parent.is_none() && self.root_id.is_none() {
            self.root_id = Some(node.id);
        }
        self.nodes.insert(node.id, node);
    }

    pub fn set_focus(&mut self, id: Option<u64>) {
        if let Some(prev) = self.focus_id {
            if let Some(n) = self.nodes.get_mut(&prev) {
                n.state.focused = false;
            }
        }
        self.focus_id = id;
        if let Some(next) = id {
            if let Some(n) = self.nodes.get_mut(&next) {
                n.state.focused = true;
            }
        }
    }

    pub fn focus_id(&self) -> Option<u64> {
        self.focus_id
    }

    /// Restricts Tab / Shift+Tab focus traversal within the subtree rooted at `modal_root_id`.
    pub fn set_focus_trap(&mut self, modal_root_id: Option<u64>) {
        self.focus_trap_root = modal_root_id;
    }

    /// Queues a screen-reader live-region announcement.
    pub fn announce(&mut self, politeness: LivePoliteness, message: impl Into<String>) {
        if politeness != LivePoliteness::Off {
            self.announcements.push_back((politeness, message.into()));
        }
    }

    /// Computes ordered focusable IDs respecting `tab_index` and any active modal focus trap.
    pub fn focus_order(&self) -> Vec<u64> {
        let start = self.focus_trap_root.or(self.root_id);
        let Some(root) = start else {
            return Vec::new();
        };

        let mut ordered = Vec::new();
        self.collect_focusable(root, &mut ordered);

        // Stable sort: positive tab_index ascending first, then tab_index == 0 in tree order.
        ordered.sort_by_key(|&(id, tab_index)| {
            let bucket = if tab_index > 0 { 0 } else { 1 };
            (bucket, tab_index, id * 0) // keep relative DFS order within equal tab_index
        });
        ordered.into_iter().map(|(id, _)| id).collect()
    }

    fn collect_focusable(&self, id: u64, out: &mut Vec<(u64, i32)>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        if node.focusable && !node.state.disabled && node.tab_index >= 0 {
            out.push((node.id, node.tab_index));
        }
        for &child in &node.children {
            self.collect_focusable(child, out);
        }
    }

    /// Advances focus forward (`forward = true`) or backward (`forward = false`) with wrap-around.
    pub fn step_focus(&mut self, forward: bool) -> Option<u64> {
        let order = self.focus_order();
        if order.is_empty() {
            return None;
        }
        let next = match self.focus_id.and_then(|cur| order.iter().position(|&id| id == cur)) {
            Some(pos) => {
                if forward {
                    order[(pos + 1) % order.len()]
                } else {
                    order[(pos + order.len() - 1) % order.len()]
                }
            }
            None => {
                if forward {
                    order[0]
                } else {
                    *order.last().unwrap()
                }
            }
        };
        self.set_focus(Some(next));
        Some(next)
    }

    /// Computes the minimal tree delta since the previous commit and snapshots current state.
    pub fn commit_diff(&mut self) -> A11yTreeUpdate {
        let mut added_or_updated = Vec::new();
        for (id, node) in &self.nodes {
            match self.prev_snapshot.get(id) {
                Some(old) if old == node => {}
                _ => added_or_updated.push(node.clone()),
            }
        }
        added_or_updated.sort_by_key(|n| n.id);

        let mut removed_ids: Vec<u64> = self
            .prev_snapshot
            .keys()
            .filter(|id| !self.nodes.contains_key(id))
            .copied()
            .collect();
        removed_ids.sort_unstable();

        self.prev_snapshot = self.nodes.clone();
        let announcements = self.announcements.drain(..).collect();

        A11yTreeUpdate {
            added_or_updated,
            removed_ids,
            focus_id: self.focus_id,
            announcements,
        }
    }

    pub fn node(&self, id: u64) -> Option<&A11yNode> {
        self.nodes.get(&id)
    }
}
