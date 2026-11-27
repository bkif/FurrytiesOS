//! `/proc/[pid]` process scanner and `SIGTERM`/`SIGKILL` signal controls.

use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use std::fs;

/// Snapshot of a single Linux process.
#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub pid: i32,
    pub name: String,
    pub state: char,
    pub rss_kib: u64,
}

/// Scans `/proc` and returns processes sorted by descending RSS memory.
pub fn scan_processes() -> Vec<ProcessEntry> {
    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return list;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        let Ok(pid) = fname.parse::<i32>() else {
            continue;
        };
        let stat_path = entry.path().join("stat");
        let status_path = entry.path().join("status");
        let Ok(stat) = fs::read_to_string(stat_path) else {
            continue;
        };
        let Some((name, state)) = parse_proc_stat_name_state(&stat) else {
            continue;
        };
        let rss_kib = fs::read_to_string(status_path)
            .ok()
            .and_then(|s| parse_vm_rss(&s))
            .unwrap_or(0);
        list.push(ProcessEntry {
            pid,
            name,
            state,
            rss_kib,
        });
    }
    list.sort_by(|a, b| b.rss_kib.cmp(&a.rss_kib));
    list
}

/// Sends `SIGTERM` or `SIGKILL` to `pid`.
pub fn send_signal(pid: i32, force_kill: bool) -> anyhow::Result<()> {
    let sig = if force_kill {
        Signal::SIGKILL
    } else {
        Signal::SIGTERM
    };
    kill(Pid::from_raw(pid), sig)?;
    Ok(())
}

fn parse_proc_stat_name_state(stat: &str) -> Option<(String, char)> {
    let lparen = stat.find('(')?;
    let rparen = stat.rfind(')')?;
    let name = stat[lparen + 1..rparen].to_string();
    let state = stat[rparen + 2..].chars().next().unwrap_or('?');
    Some((name, state))
}

fn parse_vm_rss(status: &str) -> Option<u64> {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_live_proc_entries() {
        let procs = scan_processes();
        assert!(!procs.is_empty());
    }
}
