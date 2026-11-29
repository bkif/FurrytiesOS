//! `/proc/stat` delta parser per logical core (user/nice/system/idle/iowait/irq/softirq/steal),
//! rolling EMA/SMA smoothing windows, frequency scaling, EPP, and `/proc/loadavg` parser.

use furryties_ipc::types::{CpuCoreMetrics, CpuMetrics};
use std::collections::{HashMap, VecDeque};
use std::fs;

/// Detailed tick breakdown parsed from a single `cpu` or `cpuN` row in `/proc/stat`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTickCounters {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuTickCounters {
    pub fn idle_total(self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }

    pub fn busy_total(self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    pub fn total(self) -> u64 {
        self.busy_total().saturating_add(self.idle_total())
    }
}

/// Percentage breakdown of CPU time between two consecutive samples.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CpuBreakdown {
    pub total_busy_pct: f32,
    pub user_pct: f32,
    pub system_pct: f32,
    pub iowait_pct: f32,
    pub irq_pct: f32,
    pub steal_pct: f32,
    pub idle_pct: f32,
}

impl CpuBreakdown {
    pub fn from_delta(prev: CpuTickCounters, curr: CpuTickCounters) -> Self {
        let dt = curr.total().saturating_sub(prev.total());
        if dt == 0 {
            return Self {
                idle_pct: 100.0,
                ..Self::default()
            };
        }
        let scale = 100.0 / (dt as f64);
        let d_user = (curr.user.saturating_sub(prev.user) + curr.nice.saturating_sub(prev.nice)) as f64;
        let d_sys = curr.system.saturating_sub(prev.system) as f64;
        let d_iowait = curr.iowait.saturating_sub(prev.iowait) as f64;
        let d_irq = (curr.irq.saturating_sub(prev.irq) + curr.softirq.saturating_sub(prev.softirq)) as f64;
        let d_steal = curr.steal.saturating_sub(prev.steal) as f64;
        let d_idle = curr.idle.saturating_sub(prev.idle) as f64;
        let busy = curr.busy_total().saturating_sub(prev.busy_total()) as f64;

        Self {
            total_busy_pct: (busy * scale).clamp(0.0, 100.0) as f32,
            user_pct: (d_user * scale).clamp(0.0, 100.0) as f32,
            system_pct: (d_sys * scale).clamp(0.0, 100.0) as f32,
            iowait_pct: (d_iowait * scale).clamp(0.0, 100.0) as f32,
            irq_pct: (d_irq * scale).clamp(0.0, 100.0) as f32,
            steal_pct: (d_steal * scale).clamp(0.0, 100.0) as f32,
            idle_pct: (d_idle * scale).clamp(0.0, 100.0) as f32,
        }
    }
}

/// Rolling EMA and SMA smoother for telemetry series.
#[derive(Debug, Clone)]
pub struct RollingSmoother {
    alpha: f32,
    ema: Option<f32>,
    window: VecDeque<f32>,
    max_window: usize,
}

impl RollingSmoother {
    pub fn new(alpha: f32, max_window: usize) -> Self {
        Self {
            alpha: alpha.clamp(0.05, 1.0),
            ema: None,
            window: VecDeque::with_capacity(max_window.max(1)),
            max_window: max_window.max(1),
        }
    }

    pub fn push(&mut self, value: f32) -> (f32, f32) {
        let next_ema = match self.ema {
            Some(prev) => prev * (1.0 - self.alpha) + value * self.alpha,
            None => value,
        };
        self.ema = Some(next_ema);
        if self.window.len() >= self.max_window {
            self.window.pop_front();
        }
        self.window.push_back(value);
        let sma = self.window.iter().copied().sum::<f32>() / self.window.len() as f32;
        (next_ema, sma)
    }

    pub fn ema(&self) -> f32 {
        self.ema.unwrap_or(0.0)
    }

    pub fn sma(&self) -> f32 {
        if self.window.is_empty() {
            0.0
        } else {
            self.window.iter().copied().sum::<f32>() / self.window.len() as f32
        }
    }
}

/// Extended CPU diagnostic snapshot including smoothed utilization, tick breakdown,
/// context switches/sec, and EPP (energy performance preference).
#[derive(Debug, Clone, Default)]
pub struct ExtendedCpuSnapshot {
    pub metrics: CpuMetrics,
    pub breakdown: CpuBreakdown,
    pub ema_usage_pct: f32,
    pub sma_usage_pct: f32,
    pub context_switches_delta: u64,
    pub interrupts_delta: u64,
    pub procs_running: u32,
    pub procs_blocked: u32,
    pub epp: Option<String>,
}

/// Stateful CPU sampler computing delta utilization and EMA/SMA smoothing between ticks.
pub struct CpuSampler {
    prev_total: Option<CpuTickCounters>,
    prev_cores: HashMap<usize, CpuTickCounters>,
    prev_ctxt: Option<u64>,
    prev_intr: Option<u64>,
    smoother: RollingSmoother,
    last_breakdown: CpuBreakdown,
}

impl CpuSampler {
    pub fn new() -> Self {
        Self {
            prev_total: None,
            prev_cores: HashMap::new(),
            prev_ctxt: None,
            prev_intr: None,
            smoother: RollingSmoother::new(0.35, 10),
            last_breakdown: CpuBreakdown::default(),
        }
    }

    pub fn sample(&mut self) -> CpuMetrics {
        self.sample_extended().metrics
    }

    pub fn sample_extended(&mut self) -> ExtendedCpuSnapshot {
        let content = fs::read_to_string("/proc/stat").unwrap_or_default();
        self.parse_proc_stat_extended(&content)
    }

    pub fn parse_proc_stat(&mut self, content: &str) -> CpuMetrics {
        self.parse_proc_stat_extended(content).metrics
    }

    pub fn parse_proc_stat_extended(&mut self, content: &str) -> ExtendedCpuSnapshot {
        let mut breakdown = CpuBreakdown::default();
        let mut cores = Vec::new();
        let mut ctxt_delta = 0u64;
        let mut intr_delta = 0u64;
        let mut procs_running = 0u32;
        let mut procs_blocked = 0u32;

        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("cpu ") {
                if let Some(curr) = parse_cpu_line(rest) {
                    if let Some(prev) = self.prev_total {
                        breakdown = CpuBreakdown::from_delta(prev, curr);
                    }
                    self.prev_total = Some(curr);
                }
            } else if let Some(rest) = line.strip_prefix("cpu") {
                let mut parts = rest.split_whitespace();
                if let Some(id_str) = parts.next() {
                    if let Ok(core_id) = id_str.parse::<usize>() {
                        let nums: Vec<u64> = parts.filter_map(|s| s.parse().ok()).collect();
                        if let Some(curr) = counters_from_slice(&nums) {
                            let usage = self
                                .prev_cores
                                .get(&core_id)
                                .map(|&prev| CpuBreakdown::from_delta(prev, curr).total_busy_pct)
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
            } else if let Some(rest) = line.strip_prefix("ctxt ") {
                if let Ok(curr) = rest.trim().parse::<u64>() {
                    if let Some(prev) = self.prev_ctxt {
                        ctxt_delta = curr.saturating_sub(prev);
                    }
                    self.prev_ctxt = Some(curr);
                }
            } else if let Some(rest) = line.strip_prefix("intr ") {
                if let Some(first) = rest.split_whitespace().next() {
                    if let Ok(curr) = first.parse::<u64>() {
                        if let Some(prev) = self.prev_intr {
                            intr_delta = curr.saturating_sub(prev);
                        }
                        self.prev_intr = Some(curr);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("procs_running ") {
                procs_running = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("procs_blocked ") {
                procs_blocked = rest.trim().parse().unwrap_or(0);
            }
        }

        cores.sort_by_key(|c| c.core_id);
        let avg_freq_mhz = if cores.is_empty() {
            0
        } else {
            (cores.iter().map(|c| c.freq_mhz as u64).sum::<u64>() / cores.len() as u64) as u32
        };
        let governor = read_governor().unwrap_or_else(|| "unknown".into());
        let epp = read_epp();
        let (load_1, load_5, load_15) = read_loadavg().unwrap_or((0.0, 0.0, 0.0));
        let (ema_usage_pct, sma_usage_pct) = self.smoother.push(breakdown.total_busy_pct);
        self.last_breakdown = breakdown;

        let metrics = CpuMetrics {
            total_usage_percent: breakdown.total_busy_pct,
            avg_freq_mhz,
            governor,
            cores,
            load_avg_1m: load_1,
            load_avg_5m: load_5,
            load_avg_15m: load_15,
        };

        ExtendedCpuSnapshot {
            metrics,
            breakdown,
            ema_usage_pct,
            sma_usage_pct,
            context_switches_delta: ctxt_delta,
            interrupts_delta: intr_delta,
            procs_running,
            procs_blocked,
            epp,
        }
    }

    pub fn last_breakdown(&self) -> CpuBreakdown {
        self.last_breakdown
    }
}

impl Default for CpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_cpu_line(rest: &str) -> Option<CpuTickCounters> {
    let nums: Vec<u64> = rest
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    counters_from_slice(&nums)
}

fn counters_from_slice(nums: &[u64]) -> Option<CpuTickCounters> {
    if nums.len() < 4 {
        return None;
    }
    Some(CpuTickCounters {
        user: nums[0],
        nice: nums[1],
        system: nums[2],
        idle: nums[3],
        iowait: nums.get(4).copied().unwrap_or(0),
        irq: nums.get(5).copied().unwrap_or(0),
        softirq: nums.get(6).copied().unwrap_or(0),
        steal: nums.get(7).copied().unwrap_or(0),
    })
}

pub fn parse_loadavg_str(raw: &str) -> Option<(f32, f32, f32)> {
    let mut parts = raw.split_whitespace();
    let l1 = parts.next()?.parse().ok()?;
    let l5 = parts.next()?.parse().ok()?;
    let l15 = parts.next()?.parse().ok()?;
    Some((l1, l5, l15))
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

fn read_epp() -> Option<String> {
    fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_loadavg() -> Option<(f32, f32, f32)> {
    let raw = fs::read_to_string("/proc/loadavg").ok()?;
    parse_loadavg_str(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_delta_usage_and_breakdown() {
        let mut sampler = CpuSampler::new();
        let t1 = "cpu  100 0 100 700 100 0 0 0\ncpu0 50 0 50 350 50 0 0 0\nctxt 1000\nintr 500 1 2\nprocs_running 2\nprocs_blocked 0\n";
        let t2 = "cpu  200 0 150 750 150 25 0 25\ncpu0 100 0 75 375 75 10 0 15\nctxt 1450\nintr 620 1 2\nprocs_running 3\nprocs_blocked 1\n";
        let _ = sampler.parse_proc_stat_extended(t1);
        let snap = sampler.parse_proc_stat_extended(t2);
        // Delta total = 100 user + 50 sys + 50 idle + 50 iowait + 25 irq + 25 steal = 300.
        // Busy = 100 + 50 + 25 + 25 = 200 -> 66.67%
        assert!((snap.breakdown.total_busy_pct - 66.67).abs() < 0.5);
        assert!((snap.breakdown.iowait_pct - 16.67).abs() < 0.5);
        assert!((snap.breakdown.steal_pct - 8.33).abs() < 0.5);
        assert_eq!(snap.context_switches_delta, 450);
        assert_eq!(snap.interrupts_delta, 120);
        assert_eq!(snap.procs_running, 3);
        assert_eq!(snap.procs_blocked, 1);
    }
}
