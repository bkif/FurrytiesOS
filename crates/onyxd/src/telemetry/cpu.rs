//! `/proc/stat` delta parser per logical core, frequency scaling reader, and
//! `/proc/loadavg` parser.

use onyx_ipc::types::{CpuCoreMetrics, CpuMetrics};
use std::collections::HashMap;
use std::fs;

#[derive(Debug, Clone, Copy, Default)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

/// Stateful CPU sampler computing delta utilization between ticks.
pub struct CpuSampler {
    prev_total: Option<CpuTimes>,
    prev_cores: HashMap<usize, CpuTimes>,
}

impl CpuSampler {
    pub fn new() -> Self {
        Self {
            prev_total: None,
            prev_cores: HashMap::new(),
        }
    }

    pub fn sample(&mut self) -> CpuMetrics {
        let content = fs::read_to_string("/proc/stat").unwrap_or_default();
        self.parse_proc_stat(&content)
    }

    pub fn parse_proc_stat(&mut self, content: &str) -> CpuMetrics {
        let mut total_usage = 0.0f32;
        let mut cores = Vec::new();

        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("cpu ") {
                if let Some(curr) = parse_cpu_line(rest) {
                    if let Some(prev) = self.prev_total {
                        total_usage = delta_percent(prev, curr);
                    }
                    self.prev_total = Some(curr);
                }
            } else if let Some(rest) = line.strip_prefix("cpu") {
                let mut parts = rest.split_whitespace();
                if let Some(id_str) = parts.next() {
                    if let Ok(core_id) = id_str.parse::<usize>() {
                        let nums: Vec<u64> = parts.filter_map(|s| s.parse().ok()).collect();
                        if let Some(curr) = times_from_slice(&nums) {
                            let usage = self
                                .prev_cores
                                .get(&core_id)
                                .map(|&prev| delta_percent(prev, curr))
                                .unwrap_or(0.0);
                            self.prev_cores.insert(core_id, curr);
                            let freq_mhz = read_core_freq_mhz(core_id).unwrap_or(0);
                            cores.push(CpuCoreMetrics {
                                core_id,
                                usage_percent: usage,
                                freq_mhz,
                            });
                        }
                    }
                }
            }
        }

        cores.sort_by_key(|c| c.core_id);
        let avg_freq_mhz = if cores.is_empty() {
            0
        } else {
            (cores.iter().map(|c| c.freq_mhz as u64).sum::<u64>() / cores.len() as u64) as u32
        };
        let governor = read_governor().unwrap_or_else(|| "unknown".into());
        let (load_1, load_5, load_15) = read_loadavg().unwrap_or((0.0, 0.0, 0.0));

        CpuMetrics {
            total_usage_percent: total_usage,
            avg_freq_mhz,
            governor,
            cores,
            load_avg_1m: load_1,
            load_avg_5m: load_5,
            load_avg_15m: load_15,
        }
    }
}

impl Default for CpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_cpu_line(rest: &str) -> Option<CpuTimes> {
    let nums: Vec<u64> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    times_from_slice(&nums)
}

fn times_from_slice(nums: &[u64]) -> Option<CpuTimes> {
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some(CpuTimes { idle, total })
}

fn delta_percent(prev: CpuTimes, curr: CpuTimes) -> f32 {
    let dt = curr.total.saturating_sub(prev.total);
    if dt == 0 {
        return 0.0;
    }
    let di = curr.idle.saturating_sub(prev.idle);
    let busy = dt.saturating_sub(di);
    ((busy as f64 / dt as f64) * 100.0).clamp(0.0, 100.0) as f32
}

fn read_core_freq_mhz(core_id: usize) -> Option<u32> {
    let path = format!("/sys/devices/system/cpu/cpu{core_id}/cpufreq/scaling_cur_freq");
    let raw = fs::read_to_string(path).ok()?;
    let khz: u64 = raw.trim().parse().ok()?;
    Some((khz / 1000) as u32)
}

fn read_governor() -> Option<String> {
    fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_loadavg() -> Option<(f32, f32, f32)> {
    let raw = fs::read_to_string("/proc/loadavg").ok()?;
    let mut parts = raw.split_whitespace();
    let l1 = parts.next()?.parse().ok()?;
    let l5 = parts.next()?.parse().ok()?;
    let l15 = parts.next()?.parse().ok()?;
    Some((l1, l5, l15))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_delta_usage() {
        let mut sampler = CpuSampler::new();
        let t1 = "cpu  100 0 100 800 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0\n";
        let t2 = "cpu  200 0 100 900 0 0 0 0\ncpu0 100 0 50 450 0 0 0 0\n";
        let _ = sampler.parse_proc_stat(t1);
        let m = sampler.parse_proc_stat(t2);
        assert!((m.total_usage_percent - 50.0).abs() < 0.5);
        assert_eq!(m.cores.len(), 1);
        assert!((m.cores[0].usage_percent - 50.0).abs() < 0.5);
    }
}
