//! Parent-child Linux process hierarchy tree with recursive subtree totals,
//! ancestry lookup, and expand/collapse flattened row rendering.

use crate::processes::ProcessEntry;
use std::collections::{BTreeMap, BTreeSet};

/// Node in a hierarchical process tree with recursively aggregated subtree metrics.
#[derive(Debug, Clone)]
pub struct ProcessTreeNode {
    pub entry: ProcessEntry,
    pub children: Vec<ProcessTreeNode>,
    pub subtree_cpu_percent: f32,
    pub subtree_rss_kib: u64,
    pub subtree_count: usize,
}

/// Flattened row ready for table/list rendering with indentation and branch metadata.
#[derive(Debug, Clone)]
pub struct FlattenedTreeRow {
    pub pid: i32,
    pub depth: usize,
    pub has_children: bool,
    pub collapsed: bool,
    pub prefix: String,
    pub entry: ProcessEntry,
    pub subtree_cpu_percent: f32,
    pub subtree_rss_kib: u64,
    pub subtree_count: usize,
}

/// Forest of root processes constructed from a flat [`ProcessEntry`] snapshot.
#[derive(Debug, Clone, Default)]
pub struct ProcessTree {
    pub roots: Vec<ProcessTreeNode>,
    parent_map: BTreeMap<i32, i32>,
    name_map: BTreeMap<i32, String>,
}

impl ProcessTree {
    /// Builds a cycle-safe forest from `entries`, attaching orphaned children as roots.
    pub fn build(entries: &[ProcessEntry]) -> Self {
        let mut by_pid: BTreeMap<i32, ProcessEntry> = BTreeMap::new();
        let mut children_map: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        let mut parent_map = BTreeMap::new();
        let mut name_map = BTreeMap::new();

        for e in entries {
            by_pid.insert(e.pid, e.clone());
            parent_map.insert(e.pid, e.ppid);
            name_map.insert(e.pid, e.name.clone());
        }

        let mut root_pids = Vec::new();
        for e in entries {
            if e.ppid != e.pid && by_pid.contains_key(&e.ppid) {
                children_map.entry(e.ppid).or_default().push(e.pid);
            } else {
                root_pids.push(e.pid);
            }
        }

        root_pids.sort_unstable();
        for kids in children_map.values_mut() {
            kids.sort_unstable();
        }

        let mut visited = BTreeSet::new();
        let mut roots = Vec::new();
        for pid in root_pids {
            if let Some(node) = build_node(pid, &by_pid, &children_map, &mut visited) {
                roots.push(node);
            }
        }

        // Catch any cycle members not reached from roots.
        for &pid in by_pid.keys() {
            if !visited.contains(&pid) {
                if let Some(node) = build_node(pid, &by_pid, &children_map, &mut visited) {
                    roots.push(node);
                }
            }
        }

        Self {
            roots,
            parent_map,
            name_map,
        }
    }

    /// Flattens the forest in DFS pre-order, respecting `collapsed_pids`.
    pub fn flatten(&self, collapsed_pids: &BTreeSet<i32>) -> Vec<FlattenedTreeRow> {
        let mut out = Vec::new();
        let total_roots = self.roots.len();
        for (idx, root) in self.roots.iter().enumerate() {
            let is_last = idx + 1 == total_roots;
            flatten_node(root, 0, "", is_last, true, collapsed_pids, &mut out);
        }
        out
    }

    /// Returns the ancestry chain from root down to `pid` (e.g., `["systemd", "furryties-session", "furryties-term"]`).
    pub fn ancestry_names(&self, pid: i32) -> Vec<(i32, String)> {
        let mut chain = Vec::new();
        let mut cur = pid;
        let mut seen = BTreeSet::new();
        while seen.insert(cur) {
            if let Some(name) = self.name_map.get(&cur) {
                chain.push((cur, name.clone()));
            } else {
                break;
            }
            match self.parent_map.get(&cur).copied() {
                Some(ppid) if ppid != cur && self.name_map.contains_key(&ppid) => cur = ppid,
                _ => break,
            }
        }
        chain.reverse();
        chain
    }

    /// Finds a node by PID anywhere in the forest.
    pub fn find_node(&self, pid: i32) -> Option<&ProcessTreeNode> {
        for r in &self.roots {
            if let Some(found) = find_in_node(r, pid) {
                return Some(found);
            }
        }
        None
    }

    /// Total number of nodes across all roots.
    pub fn total_nodes(&self) -> usize {
        self.roots.iter().map(|r| r.subtree_count).sum()
    }
}

fn build_node(
    pid: i32,
    by_pid: &BTreeMap<i32, ProcessEntry>,
    children_map: &BTreeMap<i32, Vec<i32>>,
    visited: &mut BTreeSet<i32>,
) -> Option<ProcessTreeNode> {
    if !visited.insert(pid) {
        return None;
    }
    let entry = by_pid.get(&pid)?.clone();
    let mut children = Vec::new();
    let mut subtree_cpu = entry.cpu_percent;
    let mut subtree_rss = entry.rss_kib;
    let mut subtree_count = 1usize;

    if let Some(kid_pids) = children_map.get(&pid) {
        for &kid in kid_pids {
            if let Some(child_node) = build_node(kid, by_pid, children_map, visited) {
                subtree_cpu += child_node.subtree_cpu_percent;
                subtree_rss = subtree_rss.saturating_add(child_node.subtree_rss_kib);
                subtree_count += child_node.subtree_count;
                children.push(child_node);
            }
        }
    }

    Some(ProcessTreeNode {
        entry,
        children,
        subtree_cpu_percent: subtree_cpu,
        subtree_rss_kib: subtree_rss,
        subtree_count,
    })
}

fn flatten_node(
    node: &ProcessTreeNode,
    depth: usize,
    ancestor_prefix: &str,
    is_last: bool,
    is_root: bool,
    collapsed_pids: &BTreeSet<i32>,
    out: &mut Vec<FlattenedTreeRow>,
) {
    let has_children = !node.children.is_empty();
    let collapsed = has_children && collapsed_pids.contains(&node.entry.pid);
    let prefix = if is_root {
        String::new()
    } else if is_last {
        format!("{ancestor_prefix}└─ ")
    } else {
        format!("{ancestor_prefix}├─ ")
    };

    out.push(FlattenedTreeRow {
        pid: node.entry.pid,
        depth,
        has_children,
        collapsed,
        prefix,
        entry: node.entry.clone(),
        subtree_cpu_percent: node.subtree_cpu_percent,
        subtree_rss_kib: node.subtree_rss_kib,
        subtree_count: node.subtree_count,
    });

    if collapsed {
        return;
    }

    let next_prefix = if is_root {
        String::new()
    } else if is_last {
        format!("{ancestor_prefix}   ")
    } else {
        format!("{ancestor_prefix}│  ")
    };

    let total = node.children.len();
    for (idx, child) in node.children.iter().enumerate() {
        flatten_node(
            child,
            depth + 1,
            &next_prefix,
            idx + 1 == total,
            false,
            collapsed_pids,
            out,
        );
    }
}

fn find_in_node(node: &ProcessTreeNode, pid: i32) -> Option<&ProcessTreeNode> {
    if node.entry.pid == pid {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_in_node(child, pid) {
            return Some(found);
        }
    }
    None
}
