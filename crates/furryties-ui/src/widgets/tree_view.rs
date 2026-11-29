//! Collapsible hierarchical TreeView widget with flattened virtualized projection,
//! fuzzy filter matching, keyboard navigation, and multi-node selection.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};
use std::collections::BTreeSet;

/// Single node inside a [`TreeView`].
#[derive(Debug, Clone)]
pub struct TreeNode<T> {
    pub id: u64,
    pub label: String,
    pub icon: Option<String>,
    pub payload: T,
    pub expanded: bool,
    pub children: Vec<TreeNode<T>>,
}

impl<T> TreeNode<T> {
    pub fn leaf(id: u64, label: impl Into<String>, payload: T) -> Self {
        Self {
            id,
            label: label.into(),
            icon: None,
            payload,
            expanded: false,
            children: Vec::new(),
        }
    }

    pub fn branch(
        id: u64,
        label: impl Into<String>,
        payload: T,
        children: Vec<TreeNode<T>>,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            icon: None,
            payload,
            expanded: true,
            children,
        }
    }

    pub fn is_branch(&self) -> bool {
        !self.children.is_empty()
    }
}

/// Flattened visible row produced by [`TreeView::visible_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleTreeRow {
    pub id: u64,
    pub depth: usize,
    pub label: String,
    pub has_children: bool,
    pub expanded: bool,
    pub selected: bool,
}

/// Stateful collapsible hierarchical tree widget used by `furryties-files` and `furryties-code`.
#[derive(Debug, Clone)]
pub struct TreeView<T> {
    pub id: u64,
    pub roots: Vec<TreeNode<T>>,
    pub selected: BTreeSet<u64>,
    pub focused: Option<u64>,
    pub row_height: f32,
    pub indent_px: f32,
    pub filter_query: String,
    pub scroll_y: f32,
}

impl<T> TreeView<T> {
    pub fn new(id: u64, roots: Vec<TreeNode<T>>) -> Self {
        let first = roots.first().map(|r| r.id);
        Self {
            id,
            roots,
            selected: BTreeSet::new(),
            focused: first,
            row_height: 28.0,
            indent_px: 18.0,
            filter_query: String::new(),
            scroll_y: 0.0,
        }
    }

    /// Toggles expansion state for the node matching `node_id`.
    pub fn toggle_expand(&mut self, node_id: u64) -> bool {
        Self::toggle_recursive(&mut self.roots, node_id)
    }

    fn toggle_recursive(nodes: &mut [TreeNode<T>], target: u64) -> bool {
        for n in nodes {
            if n.id == target {
                if n.is_branch() {
                    n.expanded = !n.expanded;
                }
                return true;
            }
            if Self::toggle_recursive(&mut n.children, target) {
                return true;
            }
        }
        false
    }

    /// Expands or collapses every branch node in the tree.
    pub fn set_all_expanded(&mut self, expanded: bool) {
        fn walk<T>(nodes: &mut [TreeNode<T>], expanded: bool) {
            for n in nodes {
                if n.is_branch() {
                    n.expanded = expanded;
                    walk(&mut n.children, expanded);
                }
            }
        }
        walk(&mut self.roots, expanded);
    }

    /// Selects a single node (clearing previous selection unless `additive` is true).
    pub fn select(&mut self, node_id: u64, additive: bool) {
        if !additive {
            self.selected.clear();
        }
        self.selected.insert(node_id);
        self.focused = Some(node_id);
    }

    /// Flattens the currently visible (expanded and filter-matching) tree rows.
    pub fn visible_rows(&self) -> Vec<VisibleTreeRow> {
        let query = self.filter_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for root in &self.roots {
            self.collect_visible(root, 0, &query, &mut out);
        }
        out
    }

    fn collect_visible(
        &self,
        node: &TreeNode<T>,
        depth: usize,
        query: &str,
        out: &mut Vec<VisibleTreeRow>,
    ) -> bool {
        let self_matches = query.is_empty() || node.label.to_ascii_lowercase().contains(query);
        let mut child_rows = Vec::new();
        let mut any_child_matches = false;

        if node.expanded || !query.is_empty() {
            for child in &node.children {
                if self.collect_visible(child, depth + 1, query, &mut child_rows) {
                    any_child_matches = true;
                }
            }
        }

        if self_matches || any_child_matches {
            out.push(VisibleTreeRow {
                id: node.id,
                depth,
                label: node.label.clone(),
                has_children: node.is_branch(),
                expanded: node.expanded || !query.is_empty(),
                selected: self.selected.contains(&node.id),
            });
            out.extend(child_rows);
            true
        } else {
            false
        }
    }

    /// Moves focus up or down across currently visible rows.
    pub fn move_focus(&mut self, delta: isize) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            self.focused = None;
            return;
        }
        let cur = self
            .focused
            .and_then(|id| rows.iter().position(|r| r.id == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).clamp(0, rows.len() as isize - 1) as usize;
        let next_id = rows[next].id;
        self.select(next_id, false);
    }
}

impl<T> StatefulWidget for TreeView<T> {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, CornerRadii::uniform(12.0), ctx.theme.glass, z);
        let rows = self.visible_rows();
        let first_idx = (self.scroll_y / self.row_height).floor().max(0.0) as usize;
        let max_rows = ((rect.height / self.row_height).ceil() as usize) + 1;

        for (local, row) in rows.iter().skip(first_idx).take(max_rows).enumerate() {
            let y = rect.y + 6.0 + (local as f32) * self.row_height;
            if y + self.row_height > rect.y + rect.height {
                break;
            }
            let row_rect = Rect::new(rect.x + 6.0, y, rect.width - 12.0, self.row_height - 2.0);
            if row.selected {
                batch.push_quad(
                    row_rect,
                    CornerRadii::uniform(6.0),
                    ColorRGBA::from_hex(&ctx.theme.primary_container, 0.72),
                    0.0,
                    z + 0.1,
                );
            }
            // Depth guide indentation lines
            for d in 0..row.depth {
                let gx = rect.x + 14.0 + d as f32 * self.indent_px;
                let guide = Rect::new(gx, y, 1.0, self.row_height);
                batch.push_quad(
                    guide,
                    CornerRadii::ZERO,
                    ColorRGBA::from_hex(&ctx.theme.outline, 0.18),
                    0.0,
                    z + 0.15,
                );
            }
        }
    }
}
