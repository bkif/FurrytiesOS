//! `/proc/[pid]` multi-file parser and delta-tracking process scanner.

use crate::processes::ProcessEntry;
use crate::sensors::parse_proc_stat;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

/// Parsed fields from `/proc/[pid]/stat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedProcStat {
    pub pid: i32,
    pub name: String,
    pub state: char,
    pub ppid: i32,
    pub pgid: i32,
    pub sid: i32,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub priority: i32,
    pub nice: i32,
    pub threads: u32,
}

/// Parsed fields from `/proc/[pid]/status`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedProcStatus {
    pub uid: u32,
    pub vm_size_kib: u64,
    pub vm_rss_kib: u64,
    pub rss_file_kib: u64,
    pub rss_shmem_kib: u64,
    pub vm_swap_kib: u64,
    pub threads: u32,
}

/// Parsed fields from `/proc/[pid]/io`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedProcIo {
    pub rchar: u64,
    pub wchar: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
struct PrevPidSample {
    cpu_ticks: u64,
    read_bytes: u64,
    write_bytes: u64,
}

/// Stateful `/proc` process scanner computing per-PID CPU% and disk I/O rates across ticks.
#[derive(Debug, Default)]
pub struct ProcessScanner {
    prev_total_jiffies: Option<u64>,
    prev_pids: HashMap<i32, PrevPidSample>,
    uid_cache: BTreeMap<u32, String>,
    cpu_count: usize,
}

impl ProcessScanner {
    pub fn new() -> Self {
        let uid_cache = fs::read_to_string("/etc/passwd")
            .map(|c| parse_etc_passwd(&c))
            .unwrap_or_default();
        let cpu_count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            prev_total_jiffies: None,
            prev_pids: HashMap::new(),
            uid_cache,
            cpu_count,
        }
    }

    /// Scans live `/proc` and updates CPU% and I/O byte-rate deltas using `elapsed_secs`.
    pub fn scan(&mut self, elapsed_secs: f64) -> Vec<ProcessEntry> {
        let dt = elapsed_secs.max(0.1);
        let total_jiffies = fs::read_to_string("/proc/stat")
            .ok()
            .map(|s| parse_proc_stat(&s).0.total());

        let total_jiffies_delta = match (total_jiffies, self.prev_total_jiffies) {
            (Some(cur), Some(prev)) => cur.saturating_sub(prev),
            _ => 0,
        };
        if let Some(cur) = total_jiffies {
            self.prev_total_jiffies = Some(cur);
        }

        let Ok(entries) = fs::read_dir("/proc") else {
            return Vec::new();
        };

        let mut list = Vec::new();
        let mut next_prev = HashMap::new();

        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let Ok(pid) = fname.parse::<i32>() else {
                continue;
            };
            let dir = entry.path();
            if let Some(mut proc_entry) = self.read_pid_dir(pid, &dir) {
                let cur_ticks = proc_entry.total_cpu_ticks();
                if let Some(prev) = self.prev_pids.get(&pid) {
                    if total_jiffies_delta > 0 {
                        let proc_delta = cur_ticks.saturating_sub(prev.cpu_ticks);
                        let raw_pct = (proc_delta as f64 / total_jiffies_delta as f64)
                            * 100.0
                            * (self.cpu_count as f64);
                        proc_entry.cpu_percent = raw_pct.clamp(0.0, 100.0 * self.cpu_count as f64) as f32;
                    }
                    proc_entry.read_rate_kib_s =
                        proc_entry.read_bytes.saturating_sub(prev.read_bytes) as f64 / 1024.0 / dt;
                    proc_entry.write_rate_kib_s =
                        proc_entry.write_bytes.saturating_sub(prev.write_bytes) as f64 / 1024.0 / dt;
                }
                next_prev.insert(
                    pid,
                    PrevPidSample {
                        cpu_ticks: cur_ticks,
                        read_bytes: proc_entry.read_bytes,
                        write_bytes: proc_entry.write_bytes,
                    },
                );
                list.push(proc_entry);
            }
        }

        self.prev_pids = next_prev;
        list.sort_by(|a, b| {
            b.cpu_percent
                .total_cmp(&a.cpu_percent)
                .then_with(|| b.rss_kib.cmp(&a.rss_kib))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        list
    }

    fn read_pid_dir(&self, pid: i32, dir: &Path) -> Option<ProcessEntry> {
        let stat_raw = fs::read_to_string(dir.join("stat")).ok()?;
        let stat = parse_proc_pid_stat(&stat_raw)?;

        let status = fs::read_to_string(dir.join("status"))
            .ok()
            .map(|s| parse_proc_status(&s))
            .unwrap_or_default();

        let cmdline = fs::read(dir.join("cmdline"))
            .ok()
            .map(|b| parse_cmdline_bytes(&b))
            .unwrap_or_default();

        let exe_path = fs::read_link(dir.join("exe"))
            .ok()
            .map(|p| p.display().to_string());

        let io = fs::read_to_string(dir.join("io"))
            .ok()
            .map(|s| parse_proc_io(&s))
            .unwrap_or_default();

        let pss_kib = fs::read_to_string(dir.join("smaps_rollup"))
            .ok()
            .and_then(|s| parse_smaps_pss_kib(&s))
            .unwrap_or(status.vm_rss_kib);

        let fd_count = fs::read_dir(dir.join("fd"))
            .map(|it| it.count())
            .unwrap_or(0);

        let cgroup = fs::read_to_string(dir.join("cgroup"))
            .ok()
            .map(|s| parse_primary_cgroup(&s))
            .unwrap_or_default();

        let user = self
            .uid_cache
            .get(&status.uid)
            .cloned()
            .unwrap_or_else(|| status.uid.to_string());

        let is_kernel_thread = cmdline.is_empty() && (stat.ppid == 2 || pid == 2);
        let shared_kib = status.rss_file_kib.saturating_add(status.rss_shmem_kib);

        Some(ProcessEntry {
            pid: stat.pid,
            ppid: stat.ppid,
            pgid: stat.pgid,
            sid: stat.sid,
            uid: status.uid,
            user,
            name: stat.name,
            cmdline,
            exe_path,
            state: stat.state,
            threads: stat.threads.max(status.threads).max(1),
            nice: stat.nice,
            priority: stat.priority,
            utime_ticks: stat.utime_ticks,
            stime_ticks: stat.stime_ticks,
            cpu_percent: 0.0,
            rss_kib: status.vm_rss_kib,
            pss_kib,
            shared_kib,
            vmsize_kib: status.vm_size_kib,
            swap_kib: status.vm_swap_kib,
            read_bytes: io.read_bytes,
            write_bytes: io.write_bytes,
            read_rate_kib_s: 0.0,
            write_rate_kib_s: 0.0,
            fd_count,
            cgroup,
            is_kernel_thread,
        })
    }
}

/// One-shot convenience scan matching legacy API.
pub fn scan_processes() -> Vec<ProcessEntry> {
    let mut scanner = ProcessScanner::new();
    let mut list = scanner.scan(1.0);
    list.sort_by(|a, b| b.rss_kib.cmp(&a.rss_kib));
    list
}

/// Parses `/proc/[pid]/stat` safely even when process `comm` contains spaces or parentheses.
pub fn parse_proc_pid_stat(stat: &str) -> Option<ParsedProcStat> {
    let lparen = stat.find('(')?;
    let rparen = stat.rfind(')')?;
    if rparen <= lparen {
        return None;
    }
    let pid: i32 = stat[..lparen].trim().parse().ok()?;
    let name = stat[lparen + 1..rparen].to_string();
    let after = stat.get(rparen + 1..)?.trim();
    let fields: Vec<&str> = after.split_whitespace().collect();
    // fields[0] = state (field 3 in proc(5))
    // fields[1] = ppid (field 4)
    // fields[2] = pgrp (field 5)
    // fields[3] = session (field 6)
    // fields[11] = utime (field 14)
    // fields[12] = stime (field 15)
    // fields[15] = priority (field 18)
    // fields[16] = nice (field 19)
    // fields[17] = num_threads (field 20)
    if fields.len() < 18 {
        return None;
    }
    let state = fields[0].chars().next().unwrap_or('?');
    Some(ParsedProcStat {
        pid,
        name,
        state,
        ppid: fields[1].parse().unwrap_or(0),
        pgid: fields[2].parse().unwrap_or(0),
        sid: fields[3].parse().unwrap_or(0),
        utime_ticks: fields[11].parse().unwrap_or(0),
        stime_ticks: fields[12].parse().unwrap_or(0),
        priority: fields[15].parse().unwrap_or(0),
        nice: fields[16].parse().unwrap_or(0),
        threads: fields[17].parse().unwrap_or(1),
    })
}

/// Parses `/proc/[pid]/status` for UID, RSS, VmSize, Swap, and Threads.
pub fn parse_proc_status(status: &str) -> ParsedProcStatus {
    let mut out = ParsedProcStatus::default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            out.uid = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("VmSize:") {
            out.vm_size_kib = parse_kib_field(rest);
        } else if let Some(rest) = line.strip_prefix("VmRSS:") {
            out.vm_rss_kib = parse_kib_field(rest);
        } else if let Some(rest) = line.strip_prefix("RssFile:") {
            out.rss_file_kib = parse_kib_field(rest);
        } else if let Some(rest) = line.strip_prefix("RssShmem:") {
            out.rss_shmem_kib = parse_kib_field(rest);
        } else if let Some(rest) = line.strip_prefix("VmSwap:") {
            out.vm_swap_kib = parse_kib_field(rest);
        } else if let Some(rest) = line.strip_prefix("Threads:") {
            out.threads = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1);
        }
    }
    out
}

fn parse_kib_field(rest: &str) -> u64 {
    rest.split_whitespace()
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Parses `/proc/[pid]/io` byte counters.
pub fn parse_proc_io(content: &str) -> ParsedProcIo {
    let mut out = ParsedProcIo::default();
    for line in content.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let val = v.trim().parse::<u64>().unwrap_or(0);
        match k.trim() {
            "rchar" => out.rchar = val,
            "wchar" => out.wchar = val,
            "read_bytes" => out.read_bytes = val,
            "write_bytes" => out.write_bytes = val,
            _ => {}
        }
    }
    out
}

/// Parses `Pss:` in KiB from `/proc/[pid]/smaps_rollup`.
pub fn parse_smaps_pss_kib(content: &str) -> Option<u64> {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("Pss:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

/// Converts NUL-delimited `/proc/[pid]/cmdline` bytes into a clean space-separated string.
pub fn parse_cmdline_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    bytes
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extracts the primary cgroup v2 path from `/proc/[pid]/cgroup`.
pub fn parse_primary_cgroup(content: &str) -> String {
    for line in content.lines() {
        let parts: Vec<&str> = line.splitn(3, ':').collect();
        if parts.len() == 3 && (parts[0] == "0" || parts[1].is_empty()) {
            return parts[2].trim().to_string();
        }
    }
    content
        .lines()
        .next()
        .and_then(|l| l.splitn(3, ':').nth(2))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Parses `/etc/passwd` into a UID -> username map.
pub fn parse_etc_passwd(content: &str) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    for line in content.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(':').collect();
        if cols.len() >= 3 {
            if let Ok(uid) = cols[2].parse::<u32>() {
                map.insert(uid, cols[0].to_string());
            }
        }
    }
    map
}
