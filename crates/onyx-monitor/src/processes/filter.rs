//! Process table search, multi-column sorting, state/preset filtering,
//! and top-N resource consumer aggregation.

use crate::processes::ProcessEntry;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Column key used to sort the process table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessSortField {
    Pid,
    Name,
    User,
    State,
    #[default]
    Cpu,
    Rss,
    Pss,
    DiskIo,
    Threads,
    Nice,
}

impl ProcessSortField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pid => "PID",
            Self::Name => "Name",
            Self::User => "User",
            Self::State => "State",
            Self::Cpu => "CPU%",
            Self::Rss => "RSS",
            Self::Pss => "PSS",
            Self::DiskIo => "Disk I/O",
            Self::Threads => "Threads",
            Self::Nice => "Nice",
        }
    }
}

/// Sort direction for process table columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SortDirection {
    Ascending,
    #[default]
    Descending,
}

impl SortDirection {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }

    pub fn indicator(self) -> &'static str {
        match self {
            Self::Ascending => "▲",
            Self::Descending => "▼",
        }
    }
}

/// Quick filter preset pills in the process monitor toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessViewPreset {
    #[default]
    All,
    UserOnly,
    RunningOnly,
    HighCpu,
    HighMemory,
    Zombies,
}

impl ProcessViewPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::UserOnly => "User",
            Self::RunningOnly => "Running",
            Self::HighCpu => "High CPU",
            Self::HighMemory => "High RAM",
            Self::Zombies => "Zombies",
        }
    }
}

/// Combined query, preset, and sort configuration for the process list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessFilter {
    pub query: String,
    pub use_regex: bool,
    pub hide_kernel_threads: bool,
    pub user_filter: Option<String>,
    pub preset: ProcessViewPreset,
    pub sort_by: ProcessSortField,
    pub direction: SortDirection,
}

impl Default for ProcessFilter {
    fn default() -> Self {
        Self {
            query: String::new(),
            use_regex: false,
            hide_kernel_threads: true,
            user_filter: None,
            preset: ProcessViewPreset::All,
            sort_by: ProcessSortField::Cpu,
            direction: SortDirection::Descending,
        }
    }
}

impl ProcessFilter {
    /// Toggles sort direction if `field` is already active, or selects `field` descending.
    pub fn select_sort(&mut self, field: ProcessSortField) {
        if self.sort_by == field {
            self.direction = self.direction.toggle();
        } else {
            self.sort_by = field;
            self.direction = match field {
                ProcessSortField::Pid | ProcessSortField::Name | ProcessSortField::User => {
                    SortDirection::Ascending
                }
                _ => SortDirection::Descending,
            };
        }
    }

    /// Applies filter predicates and sort order to `entries`, returning matching references cloned.
    pub fn apply(&self, entries: &[ProcessEntry]) -> Vec<ProcessEntry> {
        let trimmed = self.query.trim();
        let compiled_regex = if self.use_regex && !trimmed.is_empty() {
            RegexBuilder::new(trimmed).case_insensitive(true).build().ok()
        } else {
            None
        };
        let query_lower = trimmed.to_ascii_lowercase();
        let query_pid = trimmed.parse::<i32>().ok();

        let mut filtered: Vec<ProcessEntry> = entries
            .iter()
            .filter(|p| {
                if self.hide_kernel_threads && p.is_kernel_thread {
                    return false;
                }
                if let Some(ref u) = self.user_filter {
                    if !p.user.eq_ignore_ascii_case(u) {
                        return false;
                    }
                }
                let preset_ok = match self.preset {
                    ProcessViewPreset::All => true,
                    ProcessViewPreset::UserOnly => p.uid >= 1000 && !p.is_kernel_thread,
                    ProcessViewPreset::RunningOnly => p.state == 'R',
                    ProcessViewPreset::HighCpu => p.cpu_percent >= 5.0,
                    ProcessViewPreset::HighMemory => p.rss_kib >= 100 * 1024,
                    ProcessViewPreset::Zombies => p.state == 'Z',
                };
                if !preset_ok {
                    return false;
                }
                if trimmed.is_empty() {
                    return true;
                }
                if let Some(pid) = query_pid {
                    if p.pid == pid || p.ppid == pid {
                        return true;
                    }
                }
                if let Some(ref re) = compiled_regex {
                    return re.is_match(&p.name)
                        || re.is_match(&p.cmdline)
                        || re.is_match(&p.user)
                        || re.is_match(&p.cgroup);
                }
                p.name.to_ascii_lowercase().contains(&query_lower)
                    || p.cmdline.to_ascii_lowercase().contains(&query_lower)
                    || p.user.to_ascii_lowercase().contains(&query_lower)
                    || p.cgroup.to_ascii_lowercase().contains(&query_lower)
            })
            .cloned()
            .collect();

        filtered.sort_by(|a, b| {
            let ord = match self.sort_by {
                ProcessSortField::Pid => a.pid.cmp(&b.pid),
                ProcessSortField::Name => a
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase()),
                ProcessSortField::User => a.user.cmp(&b.user),
                ProcessSortField::State => a.state.cmp(&b.state),
                ProcessSortField::Cpu => a.cpu_percent.total_cmp(&b.cpu_percent),
                ProcessSortField::Rss => a.rss_kib.cmp(&b.rss_kib),
                ProcessSortField::Pss => a.pss_kib.cmp(&b.pss_kib),
                ProcessSortField::DiskIo => {
                    a.total_io_rate_kib_s().total_cmp(&b.total_io_rate_kib_s())
                }
                ProcessSortField::Threads => a.threads.cmp(&b.threads),
                ProcessSortField::Nice => a.nice.cmp(&b.nice),
            };
            let directed = match self.direction {
                SortDirection::Ascending => ord,
                SortDirection::Descending => ord.reverse(),
            };
            directed.then_with(|| a.pid.cmp(&b.pid))
        });

        filtered
    }
}

/// Aggregated resource usage grouped by executable name (e.g., all browser/cargo workers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupedResourceUsage {
    pub name: String,
    pub process_count: usize,
    pub total_cpu_percent: f32,
    pub total_rss_kib: u64,
    pub total_io_kib_s: f64,
}

/// Groups processes by `name` and returns the top `limit` groups by combined RSS.
pub fn top_consumers_by_name(entries: &[ProcessEntry], limit: usize) -> Vec<GroupedResourceUsage> {
    let mut map: BTreeMap<String, GroupedResourceUsage> = BTreeMap::new();
    for p in entries {
        let agg = map
            .entry(p.name.clone())
            .or_insert_with(|| GroupedResourceUsage {
                name: p.name.clone(),
                process_count: 0,
                total_cpu_percent: 0.0,
                total_rss_kib: 0,
                total_io_kib_s: 0.0,
            });
        agg.process_count += 1;
        agg.total_cpu_percent += p.cpu_percent;
        agg.total_rss_kib = agg.total_rss_kib.saturating_add(p.rss_kib);
        agg.total_io_kib_s += p.total_io_rate_kib_s();
    }
    let mut groups: Vec<_> = map.into_values().collect();
    groups.sort_by(|a, b| {
        b.total_rss_kib
            .cmp(&a.total_rss_kib)
            .then_with(|| b.total_cpu_percent.total_cmp(&a.total_cpu_percent))
    });
    groups.truncate(limit);
    groups
}
