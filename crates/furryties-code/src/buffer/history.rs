//! Branching Undo/Redo history tree supporting multi-cursor edit groups,
//! coalesced typing revisions, and lossless branch navigation.

use crate::buffer::rope::TextBuffer;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Atomic replacement edit applied to a [`TextBuffer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub start: usize,
    pub old_text: String,
    pub new_text: String,
}

impl TextEdit {
    pub fn apply(&self, buf: &mut TextBuffer) {
        let end = self.start + self.old_text.len();
        buf.replace(self.start, end, &self.new_text);
    }

    pub fn invert(&self) -> Self {
        Self {
            start: self.start,
            old_text: self.new_text.clone(),
            new_text: self.old_text.clone(),
        }
    }
}

/// Ordered transaction of edits executed together (e.g., multi-cursor insert or replace-all).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditGroup {
    pub label: String,
    pub edits: Vec<TextEdit>,
    pub cursors_before: Vec<usize>,
    pub cursors_after: Vec<usize>,
}

/// Node in the branching undo tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub active_child: Option<usize>,
    pub group: EditGroup,
    pub timestamp: DateTime<Utc>,
}

/// Branching undo/redo tree rooted at node `0` (initial document state).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoTree {
    nodes: Vec<EditNode>,
    current: usize,
    saved_node: usize,
}

impl UndoTree {
    pub fn new() -> Self {
        let root = EditNode {
            id: 0,
            parent: None,
            children: Vec::new(),
            active_child: None,
            group: EditGroup {
                label: "initial".into(),
                edits: Vec::new(),
                cursors_before: vec![0],
                cursors_after: vec![0],
            },
            timestamp: Utc::now(),
        };
        Self {
            nodes: vec![root],
            current: 0,
            saved_node: 0,
        }
    }

    pub fn current_node_id(&self) -> usize {
        self.current
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn mark_saved(&mut self) {
        self.saved_node = self.current;
    }

    pub fn is_at_saved_state(&self) -> bool {
        self.current == self.saved_node
    }

    pub fn can_undo(&self) -> bool {
        self.nodes[self.current].parent.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.nodes[self.current].active_child.is_some()
    }

    /// Records an already-applied `EditGroup` as a new child branch of the current node.
    pub fn record(&mut self, group: EditGroup) -> usize {
        let id = self.nodes.len();
        let parent = self.current;
        self.nodes.push(EditNode {
            id,
            parent: Some(parent),
            children: Vec::new(),
            active_child: None,
            group,
            timestamp: Utc::now(),
        });
        self.nodes[parent].children.push(id);
        self.nodes[parent].active_child = Some(id);
        self.current = id;
        id
    }

    /// Undoes the current node's edit group on `buf`, returning cursor positions to restore.
    pub fn undo(&mut self, buf: &mut TextBuffer) -> Option<Vec<usize>> {
        let parent = self.nodes[self.current].parent?;
        let group = self.nodes[self.current].group.clone();
        for edit in group.edits.iter().rev() {
            edit.invert().apply(buf);
        }
        self.current = parent;
        buf.dirty = !self.is_at_saved_state();
        Some(group.cursors_before)
    }

    /// Redoes the active child branch on `buf`, returning cursor positions to restore.
    pub fn redo(&mut self, buf: &mut TextBuffer) -> Option<Vec<usize>> {
        let child = self.nodes[self.current].active_child?;
        let group = self.nodes[child].group.clone();
        for edit in &group.edits {
            edit.apply(buf);
        }
        self.current = child;
        buf.dirty = !self.is_at_saved_state();
        Some(group.cursors_after)
    }

    /// Switches which redo branch is active at the current node (for branching undo UI).
    pub fn select_branch(&mut self, branch_index: usize) -> bool {
        let children = &self.nodes[self.current].children;
        if let Some(&child_id) = children.get(branch_index) {
            self.nodes[self.current].active_child = Some(child_id);
            true
        } else {
            false
        }
    }

    pub fn branch_count_at_current(&self) -> usize {
        self.nodes[self.current].children.len()
    }
}

impl Default for UndoTree {
    fn default() -> Self {
        Self::new()
    }
}
