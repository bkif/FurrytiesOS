//! Linux process monitoring subsystem: `/proc/[pid]` scanner, hierarchy tree,
//! safe POSIX signal dispatch, and multi-column filtering/sorting.

pub mod filter;
pub mod scanner;
pub mod signals;
pub mod tree;

pub use filter::{ProcessFilter, ProcessSortField, ProcessViewPreset, SortDirection};
pub use scanner::{scan_processes, ProcessScanner};
pub use signals::{
    send_signal, send_signal_checked, BatchSignalReport, ProcessSignal, SignalAuditEntry,
    SignalGuardrailError, SignalPolicy,
};
pub use tree::{FlattenedTreeRow, ProcessTree, ProcessTreeNode};

use serde::{Deserialize, Serialize};

/// Rich snapshot of a single Linux process collected from `/proc/[pid]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    pub sid: i32,
    pub uid: u32,
    pub user: String,
    pub name: String,
    pub cmdline: String,
    pub exe_path: Option<String>,
    pub state: char,
    pub threads: u32,
    pub nice: i32,
    pub priority: i32,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub cpu_percent: f32,
    pub rss_kib: u64,
    pub pss_kib: u64,
    pub shared_kib: u64,
    pub vmsize_kib: u64,
    pub swap_kib: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub read_rate_kib_s: f64,
    pub write_rate_kib_s: f64,
    pub fd_count: usize,
    pub cgroup: String,
    pub is_kernel_thread: bool,
}

impl ProcessEntry {
    /// Returns a human-readable state label matching Linux `proc(5)`.
    pub fn state_label(&self) -> &'static str {
        match self.state {
            'R' => "Running",
            'S' => "Sleeping",
            'D' => "DiskSleep",
            'Z' => "Zombie",
            'T' => "Stopped",
            't' => "Tracing",
            'I' => "Idle",
            'X' | 'x' => "Dead",
            _ => "Unknown",
        }
    }

    pub fn is_zombie(&self) -> bool {
        self.state == 'Z'
    }

    pub fn is_running(&self) -> bool {
        self.state == 'R'
    }

    pub fn total_cpu_ticks(&self) -> u64 {
        self.utime_ticks.saturating_add(self.stime_ticks)
    }

    pub fn total_io_rate_kib_s(&self) -> f64 {
        self.read_rate_kib_s + self.write_rate_kib_s
    }

    pub fn display_command(&self) -> &str {
        if self.cmdline.is_empty() {
            &self.name
        } else {
            &self.cmdline
        }
    }
}

/// Summary statistics across an entire process table snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcessSummary {
    pub total: usize,
    pub running: usize,
    pub sleeping: usize,
    pub disk_sleep: usize,
    pub stopped: usize,
    pub zombies: usize,
    pub kernel_threads: usize,
    pub total_threads: u64,
    pub total_rss_kib: u64,
    pub total_pss_kib: u64,
}

impl ProcessSummary {
    pub fn from_entries(entries: &[ProcessEntry]) -> Self {
        let mut s = Self {
            total: entries.len(),
            ..Default::default()
        };
        for p in entries {
            match p.state {
                'R' => s.running += 1,
                'S' | 'I' => s.sleeping += 1,
                'D' => s.disk_sleep += 1,
                'T' | 't' => s.stopped += 1,
                'Z' => s.zombies += 1,
                _ => {}
            }
            if p.is_kernel_thread {
                s.kernel_threads += 1;
            }
            s.total_threads = s.total_threads.saturating_add(p.threads as u64);
            s.total_rss_kib = s.total_rss_kib.saturating_add(p.rss_kib);
            s.total_pss_kib = s.total_pss_kib.saturating_add(p.pss_kib);
        }
        s
    }
}
