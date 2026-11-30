//! Interactive `/proc/[pid]` process tree viewer, parser, and safe signal guardrail
//! for `furryties-monitor`.
//!
//! Features:
//! - Spec-accurate `/proc/[pid]/stat` parser that safely handles process names
//!   containing spaces and nested parentheses (`(Web Content)` / `(foo (bar))`)
//! - `/proc/[pid]/status` `VmRSS` parser
//! - Hierarchical parent->child process tree with deterministic Unicode box-drawing
//!   connectors (`├─ `, `└─ `, `│  `), collapse/expand toggles, multi-column sorting,
//!   and ancestor-preserving live search filtering
//! - Subtree aggregate CPU & RSS computation
//! - Safe signal dispatch guardrail blocking PID 1 (`systemd`), `kthreadd` kernel
//!   threads, and self-termination while flagging `SIGKILL` for confirmation

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Linux kernel process execution state from `/proc/[pid]/stat` field 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcState {
    Running,
    Sleeping,
    DiskSleep,
    Stopped,
    Zombie,
    Idle,
    Unknown(char),
}

impl ProcState {
    pub fn from_char(c: char) -> Self {
        match c {
            'R' => Self::Running,
            'S' => Self::Sleeping,
            'D' => Self::DiskSleep,
            'T' | 't' => Self::Stopped,
            'Z' => Self::Zombie,
            'I' => Self::Idle,
            other => Self::Unknown(other),
        }
    }

    pub fn code(self) -> char {
        match self {
            Self::Running => 'R',
            Self::Sleeping => 'S',
            Self::DiskSleep => 'D',
            Self::Stopped => 'T',
            Self::Zombie => 'Z',
            Self::Idle => 'I',
            Self::Unknown(c) => c,
        }
    }
}

/// Raw fields parsed from `/proc/[pid]/stat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcStatInfo {
    pub pid: i32,
    pub comm: String,
    pub state: ProcState,
    pub ppid: i32,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub nice: i64,
    pub num_threads: i64,
    pub rss_pages: u64,
}

/// Parses a single `/proc/[pid]/stat` line safely even when `comm` includes
/// whitespace or nested parentheses.
pub fn parse_proc_stat(raw: &str) -> Option<ProcStatInfo> {
    let trimmed = raw.trim();
    let open = trimmed.find('(')?;
    let close = trimmed.rfind(')')?;
    if close <= open {
        return None;
    }

    let pid = trimmed[..open].trim().parse::<i32>().ok()?;
    let comm = trimmed[open + 1..close].to_string();
    let rest: Vec<&str> = trimmed[close + 1..].split_whitespace().collect();
    // rest[0] = state (field 3), rest[1] = ppid (field 4),
    // rest[11] = utime (field 14), rest[12] = stime (field 15),
    // rest[16] = nice (field 19), rest[17] = num_threads (field 20),
    // rest[21] = rss (field 24)
    if rest.len() < 22 {
        return None;
    }

    let state = ProcState::from_char(rest[0].chars().next()?);
    let ppid = rest[1].parse::<i32>().ok()?;
    let utime_ticks = rest[11].parse::<u64>().ok()?;
    let stime_ticks = rest[12].parse::<u64>().ok()?;
    let nice = rest[16].parse::<i64>().ok()?;
    let num_threads = rest[17].parse::<i64>().ok()?;
    let rss_pages = rest[21].parse::<u64>().ok()?;

    Some(ProcStatInfo {
        pid,
        comm,
        state,
        ppid,
        utime_ticks,
        stime_ticks,
        nice,
        num_threads,
        rss_pages,
    })
}

/// Extracts `VmRSS:` in KiB from `/proc/[pid]/status`.
pub fn parse_proc_status_rss_kib(raw: &str) -> Option<u64> {
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let num_str = rest.split_whitespace().next()?;
            return num_str.parse::<u64>().ok();
        }
    }
    None
}

/// Single process node stored in [`ProcessTreeView`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcNode {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub cmdline: String,
    pub state: ProcState,
    pub cpu_percent: f32,
    pub rss_kib: u64,
    pub threads: u32,
}

impl ProcNode {
    /// Returns `true` for `kthreadd` (PID 2) and its direct kernel worker threads.
    pub fn is_kernel_thread(&self) -> bool {
        self.pid == 2 || self.ppid == 2
    }
}

/// Ordering applied among sibling processes at each depth level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProcSortKey {
    #[default]
    CpuDesc,
    RssDesc,
    PidAsc,
    NameAsc,
}

/// Flattened row ready to render inside the `furryties-monitor` process table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderedTreeRow {
    pub pid: i32,
    pub ppid: i32,
    pub depth: usize,
    pub prefix: String,
    pub name: String,
    pub cmdline: String,
    pub state: ProcState,
    pub cpu_percent: f32,
    pub rss_kib: u64,
    pub threads: u32,
    pub has_children: bool,
    pub collapsed: bool,
    pub matches_search: bool,
}

/// Subtree resource rollup for a process and all its descendants.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubtreeTotals {
    pub process_count: usize,
    pub total_cpu_percent: f32,
    pub total_rss_kib: u64,
    pub total_threads: u32,
}

/// Validated signal plan returned by [`ProcessTreeView::validate_signal_target`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafeSignalPlan {
    pub pid: i32,
    pub process_name: String,
    pub signal_name: String,
    pub signal_number: i32,
    pub requires_confirmation: bool,
}

/// Stateful hierarchical process tree controller.
#[derive(Debug, Clone, Default)]
pub struct ProcessTreeView {
    pub nodes: BTreeMap<i32, ProcNode>,
    pub collapsed: HashSet<i32>,
    pub sort_key: ProcSortKey,
    pub search_query: String,
    pub hide_kernel_threads: bool,
    pub selected_pid: Option<i32>,
}

impl ProcessTreeView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the process snapshot while preserving collapsed state for surviving PIDs.
    pub fn rebuild(&mut self, entries: Vec<ProcNode>) {
        self.nodes.clear();
        for node in entries {
            self.nodes.insert(node.pid, node);
        }
        self.collapsed.retain(|pid| self.nodes.contains_key(pid));
        if let Some(sel) = self.selected_pid {
            if !self.nodes.contains_key(&sel) {
                self.selected_pid = None;
            }
        }
    }

    pub fn toggle_collapse(&mut self, pid: i32) {
        if !self.collapsed.remove(&pid) {
            self.collapsed.insert(pid);
        }
    }

    pub fn expand_all(&mut self) {
        self.collapsed.clear();
    }

    pub fn collapse_all(&mut self) {
        let parents: HashSet<i32> = self.nodes.values().map(|n| n.ppid).collect();
        self.collapsed = parents
            .into_iter()
            .filter(|pid| self.nodes.contains_key(pid))
            .collect();
    }

    pub fn set_sort(&mut self, key: ProcSortKey) {
        self.sort_key = key;
    }

    pub fn set_search(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
    }

    /// Computes aggregate CPU, RSS, and thread totals for `pid` and all its descendants.
    pub fn subtree_totals(&self, root_pid: i32) -> Option<SubtreeTotals> {
        let root = self.nodes.get(&root_pid)?;
        let children = self.build_children_map(None);
        let mut totals = SubtreeTotals {
            process_count: 0,
            total_cpu_percent: 0.0,
            total_rss_kib: 0,
            total_threads: 0,
        };
        let mut stack = vec![root.pid];
        let mut visited = HashSet::new();
        while let Some(pid) = stack.pop() {
            if !visited.insert(pid) {
                continue;
            }
            if let Some(node) = self.nodes.get(&pid) {
                totals.process_count += 1;
                totals.total_cpu_percent += node.cpu_percent;
                totals.total_rss_kib += node.rss_kib;
                totals.total_threads += node.threads;
                if let Some(kids) = children.get(&pid) {
                    for &kid in kids {
                        stack.push(kid);
                    }
                }
            }
        }
        Some(totals)
    }

    /// Produces the visible flattened rows with tree connector prefixes (`├─ `, `└─ `, `│  `).
    /// When `search_query` is non-empty, matching processes and all their ancestors remain
    /// visible so hierarchy context is never lost.
    pub fn flatten_rows(&self) -> Vec<RenderedTreeRow> {
        let needle = self.search_query.trim().to_ascii_lowercase();
        let (visible_set, direct_matches) = self.compute_visibility(&needle);
        let children_map = self.build_children_map(Some(&visible_set));

        let mut roots: Vec<i32> = visible_set
            .iter()
            .copied()
            .filter(|pid| {
                self.nodes
                    .get(pid)
                    .map(|n| n.ppid <= 0 || n.ppid == n.pid || !visible_set.contains(&n.ppid))
                    .unwrap_or(false)
            })
            .collect();
        self.sort_pids(&mut roots);

        let mut rows = Vec::with_capacity(visible_set.len());
        let mut visited = HashSet::new();
        let mut ancestor_has_more: Vec<bool> = Vec::new();

        for (idx, root_pid) in roots.iter().enumerate() {
            let is_last = idx + 1 == roots.len();
            self.emit_recursive(
                *root_pid,
                0,
                is_last,
                &mut ancestor_has_more,
                &children_map,
                &direct_matches,
                &mut visited,
                &mut rows,
            );
        }

        rows
    }

    /// Validates whether sending `SIGTERM` (15) or `SIGKILL` (9) to `pid` is permitted.
    /// Protects PID 1 (`systemd`), kernel threads, and the monitor's own PID.
    pub fn validate_signal_target(
        &self,
        pid: i32,
        force_kill: bool,
    ) -> Result<SafeSignalPlan, String> {
        if pid <= 1 {
            return Err("Refusing to signal PID <= 1 (init / systemd)".to_string());
        }
        if pid == std::process::id() as i32 {
            return Err("Refusing to signal the active furryties-monitor process".to_string());
        }
        let node = self
            .nodes
            .get(&pid)
            .ok_or_else(|| format!("Process {pid} not found in current tree"))?;
        if node.is_kernel_thread() {
            return Err(format!(
                "Refusing to signal kernel thread {} (PID {pid})",
                node.name
            ));
        }

        Ok(SafeSignalPlan {
            pid,
            process_name: node.name.clone(),
            signal_name: if force_kill { "SIGKILL" } else { "SIGTERM" }.to_string(),
            signal_number: if force_kill { 9 } else { 15 },
            requires_confirmation: force_kill || node.rss_kib >= 1_048_576,
        })
    }

    fn compute_visibility(&self, needle: &str) -> (HashSet<i32>, HashSet<i32>) {
        let mut visible = HashSet::new();
        let mut direct_matches = HashSet::new();

        for node in self.nodes.values() {
            if self.hide_kernel_threads && node.is_kernel_thread() {
                continue;
            }
            if needle.is_empty() {
                visible.insert(node.pid);
                continue;
            }
            let matched = node.name.to_ascii_lowercase().contains(needle)
                || node.cmdline.to_ascii_lowercase().contains(needle)
                || node.pid.to_string().contains(needle);
            if matched {
                direct_matches.insert(node.pid);
                // Walk ancestor chain up to root so matching children stay nested properly.
                let mut cur = node.pid;
                let mut hops = 0usize;
                while hops < 64 {
                    if !visible.insert(cur) {
                        break;
                    }
                    let Some(parent) = self.nodes.get(&cur).map(|n| n.ppid) else {
                        break;
                    };
                    if parent <= 0 || parent == cur || !self.nodes.contains_key(&parent) {
                        break;
                    }
                    cur = parent;
                    hops += 1;
                }
            }
        }

        (visible, direct_matches)
    }

    fn build_children_map(&self, filter: Option<&HashSet<i32>>) -> HashMap<i32, Vec<i32>> {
        let mut map: HashMap<i32, Vec<i32>> = HashMap::new();
        for node in self.nodes.values() {
            if let Some(set) = filter {
                if !set.contains(&node.pid) {
                    continue;
                }
            }
            if node.ppid > 0 && node.ppid != node.pid && self.nodes.contains_key(&node.ppid) {
                map.entry(node.ppid).or_default().push(node.pid);
            }
        }
        for kids in map.values_mut() {
            self.sort_pids(kids);
        }
        map
    }

    fn sort_pids(&self, pids: &mut [i32]) {
        pids.sort_by(|a, b| {
            let na = &self.nodes[a];
            let nb = &self.nodes[b];
            let ord = match self.sort_key {
                ProcSortKey::CpuDesc => nb.cpu_percent.total_cmp(&na.cpu_percent),
                ProcSortKey::RssDesc => nb.rss_kib.cmp(&na.rss_kib),
                ProcSortKey::PidAsc => na.pid.cmp(&nb.pid),
                ProcSortKey::NameAsc => na
                    .name
                    .to_ascii_lowercase()
                    .cmp(&nb.name.to_ascii_lowercase()),
            };
            ord.then_with(|| na.pid.cmp(&nb.pid))
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_recursive(
        &self,
        pid: i32,
        depth: usize,
        is_last: bool,
        ancestor_has_more: &mut Vec<bool>,
        children_map: &HashMap<i32, Vec<i32>>,
        direct_matches: &HashSet<i32>,
        visited: &mut HashSet<i32>,
        out: &mut Vec<RenderedTreeRow>,
    ) {
        if !visited.insert(pid) {
            return;
        }
        let Some(node) = self.nodes.get(&pid) else {
            return;
        };

        let mut prefix = String::new();
        if depth > 0 {
            for &has_more in ancestor_has_more.iter().skip(1) {
                prefix.push_str(if has_more { "│  " } else { "   " });
            }
            prefix.push_str(if is_last { "└─ " } else { "├─ " });
        }

        let kids = children_map.get(&pid).map(Vec::as_slice).unwrap_or(&[]);
        let has_children = !kids.is_empty();
        // When an active search filter is set, expand matched branches automatically.
        let collapsed = self.search_query.trim().is_empty() && self.collapsed.contains(&pid);

        out.push(RenderedTreeRow {
            pid: node.pid,
            ppid: node.ppid,
            depth,
            prefix,
            name: node.name.clone(),
            cmdline: node.cmdline.clone(),
            state: node.state,
            cpu_percent: node.cpu_percent,
            rss_kib: node.rss_kib,
            threads: node.threads,
            has_children,
            collapsed,
            matches_search: direct_matches.contains(&pid),
        });

        if collapsed || kids.is_empty() {
            return;
        }

        ancestor_has_more.push(!is_last);
        for (idx, &kid_pid) in kids.iter().enumerate() {
            let kid_is_last = idx + 1 == kids.len();
            self.emit_recursive(
                kid_pid,
                depth + 1,
                kid_is_last,
                ancestor_has_more,
                children_map,
                direct_matches,
                visited,
                out,
            );
        }
        ancestor_has_more.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_stat_handles_parens_and_spaces() {
        let line = "4210 (Web Content (GPU)) S 1200 4210 1200 0 -1 4194304 100 0 0 0 150 45 0 0 20 0 12 0 5000 100000 8192 18446744073709551615";
        let info = parse_proc_stat(line).expect("should parse stat");
        assert_eq!(info.pid, 4210);
        assert_eq!(info.comm, "Web Content (GPU)");
        assert_eq!(info.state, ProcState::Sleeping);
        assert_eq!(info.ppid, 1200);
        assert_eq!(info.utime_ticks, 150);
        assert_eq!(info.stime_ticks, 45);
        assert_eq!(info.num_threads, 12);
        assert_eq!(info.rss_pages, 8192);

        let status = "Name:\tWeb Content\nVmSize:\t1200000 kB\nVmRSS:\t245760 kB\n";
        assert_eq!(parse_proc_status_rss_kib(status), Some(245_760));
    }

    #[test]
    fn tree_view_connectors_search_ancestors_and_signal_guard() {
        let mut view = ProcessTreeView::new();
        view.rebuild(vec![
            ProcNode {
                pid: 1,
                ppid: 0,
                name: "systemd".into(),
                cmdline: "/sbin/init".into(),
                state: ProcState::Sleeping,
                cpu_percent: 0.2,
                rss_kib: 14_000,
                threads: 1,
            },
            ProcNode {
                pid: 2,
                ppid: 0,
                name: "kthreadd".into(),
                cmdline: String::new(),
                state: ProcState::Sleeping,
                cpu_percent: 0.0,
                rss_kib: 0,
                threads: 1,
            },
            ProcNode {
                pid: 100,
                ppid: 1,
                name: "furryties-compositor".into(),
                cmdline: "/usr/bin/furryties-compositor".into(),
                state: ProcState::Running,
                cpu_percent: 8.5,
                rss_kib: 180_000,
                threads: 4,
            },
            ProcNode {
                pid: 200,
                ppid: 100,
                name: "ffmpeg".into(),
                cmdline: "ffmpeg -i default.mp4".into(),
                state: ProcState::Running,
                cpu_percent: 12.0,
                rss_kib: 95_000,
                threads: 3,
            },
            ProcNode {
                pid: 201,
                ppid: 100,
                name: "furryties-shell".into(),
                cmdline: "/usr/bin/furryties-shell".into(),
                state: ProcState::Sleeping,
                cpu_percent: 2.1,
                rss_kib: 64_000,
                threads: 2,
            },
        ]);

        let totals = view.subtree_totals(100).unwrap();
        assert_eq!(totals.process_count, 3);
        assert_eq!(totals.total_rss_kib, 339_000);

        view.set_search("ffmpeg");
        let filtered = view.flatten_rows();
        assert_eq!(filtered.len(), 3); // systemd -> compositor -> ffmpeg
        assert_eq!(filtered[2].pid, 200);
        assert!(filtered[2].matches_search);
        assert!(filtered[2].prefix.ends_with("└─ "));

        assert!(view.validate_signal_target(1, false).is_err());
        assert!(view.validate_signal_target(2, true).is_err());
        let plan = view.validate_signal_target(200, true).unwrap();
        assert_eq!(plan.signal_number, 9);
        assert!(plan.requires_confirmation);
    }
}
