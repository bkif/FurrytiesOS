//! Multi-resolution telemetry ring buffers, quantile/percentile analytics,
//! EMA/SMA smoothing, per-core CPU history, and z-score anomaly detection.

use chrono::{DateTime, Utc};
use furryties_ipc::app_types::{BatteryMetrics, DiskReport, ThermalReport};
use furryties_ipc::types::{HardwareMetrics, NetworkState};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Raw 1-second resolution buffer capacity (5 minutes).
pub const HISTORY_CAPACITY: usize = 300;
/// 10-second rollup capacity (1 hour).
pub const HISTORY_10S_CAPACITY: usize = 360;
/// 60-second rollup capacity (4 hours).
pub const HISTORY_60S_CAPACITY: usize = 240;

/// Selectable time-window granularity for charts and analytics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TimeResolution {
    #[default]
    OneSec,
    TenSec,
    SixtySec,
}

impl TimeResolution {
    pub fn label(self) -> &'static str {
        match self {
            Self::OneSec => "1s (5m)",
            Self::TenSec => "10s (1h)",
            Self::SixtySec => "60s (4h)",
        }
    }

    pub fn step_seconds(self) -> u64 {
        match self {
            Self::OneSec => 1,
            Self::TenSec => 10,
            Self::SixtySec => 60,
        }
    }
}

/// Statistical summary computed over a slice of telemetry samples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct SeriesStats {
    pub count: usize,
    pub latest: f32,
    pub min: f32,
    pub max: f32,
    pub mean: f32,
    pub stddev: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub ema: f32,
}

/// Fixed-capacity ring buffer of `f32` telemetry samples with analytics helpers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RingBuffer {
    data: VecDeque<f32>,
    cap: usize,
    ema_alpha: f32,
    ema_value: Option<f32>,
    total_pushed: u64,
}

impl RingBuffer {
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            data: VecDeque::with_capacity(cap),
            cap,
            ema_alpha: 0.2,
            ema_value: None,
            total_pushed: 0,
        }
    }

    pub fn with_ema_alpha(mut self, alpha: f32) -> Self {
        self.ema_alpha = alpha.clamp(0.01, 1.0);
        self
    }

    pub fn push(&mut self, value: f32) {
        let clean = if value.is_finite() { value } else { 0.0 };
        if self.data.len() >= self.cap {
            self.data.pop_front();
        }
        self.data.push_back(clean);
        self.total_pushed = self.total_pushed.saturating_add(1);
        self.ema_value = Some(match self.ema_value {
            Some(prev) => self.ema_alpha * clean + (1.0 - self.ema_alpha) * prev,
            None => clean,
        });
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn capacity(&self) -> usize {
        self.cap
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn total_pushed(&self) -> u64 {
        self.total_pushed
    }

    pub fn latest(&self) -> Option<f32> {
        self.data.back().copied()
    }

    pub fn ema(&self) -> f32 {
        self.ema_value.unwrap_or(0.0)
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.ema_value = None;
        self.total_pushed = 0;
    }

    pub fn as_vec(&self) -> Vec<f32> {
        self.data.iter().copied().collect()
    }

    /// Returns the most recent `limit` samples in chronological order.
    pub fn tail(&self, limit: usize) -> Vec<f32> {
        if limit == 0 || self.data.is_empty() {
            return Vec::new();
        }
        let skip = self.data.len().saturating_sub(limit);
        self.data.iter().skip(skip).copied().collect()
    }

    /// Simple moving average over the last `window` samples.
    pub fn sma(&self, window: usize) -> f32 {
        let n = window.min(self.data.len());
        if n == 0 {
            return 0.0;
        }
        let sum: f64 = self.data.iter().rev().take(n).map(|&v| v as f64).sum();
        (sum / n as f64) as f32
    }

    /// Downsamples the buffer to at most `max_points` points using bucket means.
    pub fn downsampled(&self, max_points: usize) -> Vec<f32> {
        if max_points == 0 || self.data.is_empty() {
            return Vec::new();
        }
        if self.data.len() <= max_points {
            return self.as_vec();
        }
        let raw = self.as_vec();
        let mut out = Vec::with_capacity(max_points);
        let stride = raw.len() as f64 / max_points as f64;
        for idx in 0..max_points {
            let start = (idx as f64 * stride).floor() as usize;
            let end = (((idx + 1) as f64 * stride).ceil() as usize)
                .min(raw.len())
                .max(start + 1);
            let slice = &raw[start..end];
            let avg = slice.iter().map(|&v| v as f64).sum::<f64>() / slice.len() as f64;
            out.push(avg as f32);
        }
        out
    }

    /// Computes min, max, mean, stddev, p50, p95, p99, and current EMA.
    pub fn stats(&self) -> SeriesStats {
        if self.data.is_empty() {
            return SeriesStats::default();
        }
        let mut sorted = self.as_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let count = sorted.len();
        let min = sorted[0];
        let max = sorted[count - 1];
        let sum: f64 = sorted.iter().map(|&v| v as f64).sum();
        let mean = (sum / count as f64) as f32;
        let var: f64 = sorted
            .iter()
            .map(|&v| {
                let d = v as f64 - mean as f64;
                d * d
            })
            .sum::<f64>()
            / count as f64;
        let stddev = var.sqrt() as f32;
        SeriesStats {
            count,
            latest: self.latest().unwrap_or(0.0),
            min,
            max,
            mean,
            stddev,
            p50: linear_quantile(&sorted, 0.50),
            p95: linear_quantile(&sorted, 0.95),
            p99: linear_quantile(&sorted, 0.99),
            ema: self.ema(),
        }
    }

    /// Computes the z-score of the latest sample relative to historical distribution.
    pub fn latest_z_score(&self) -> Option<f32> {
        if self.data.len() < 8 {
            return None;
        }
        let stats = self.stats();
        if stats.stddev < 1e-5 {
            return Some(0.0);
        }
        Some((stats.latest - stats.mean) / stats.stddev)
    }

    /// Returns whether the latest sample is a high-side statistical spike (`z >= sigma`).
    pub fn is_spike(&self, sigma_threshold: f32) -> bool {
        self.latest_z_score()
            .map(|z| z >= sigma_threshold)
            .unwrap_or(false)
    }
}

/// Linearly interpolated quantile on a non-empty sorted slice (`q` in `0.0..=1.0`).
pub fn linear_quantile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let clamped = q.clamp(0.0, 1.0);
    let pos = clamped * (sorted.len() - 1) as f32;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        let frac = pos - lo as f32;
        sorted[lo] * (1.0 - frac) + sorted[hi] * frac
    }
}

/// Multi-resolution series maintaining 1s raw, 10s averaged, and 60s averaged tiers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiResSeries {
    pub sec1: RingBuffer,
    pub sec10: RingBuffer,
    pub sec60: RingBuffer,
    acc10_sum: f64,
    acc10_count: usize,
    acc60_sum: f64,
    acc60_count: usize,
}

impl MultiResSeries {
    pub fn new() -> Self {
        Self {
            sec1: RingBuffer::new(HISTORY_CAPACITY),
            sec10: RingBuffer::new(HISTORY_10S_CAPACITY),
            sec60: RingBuffer::new(HISTORY_60S_CAPACITY),
            acc10_sum: 0.0,
            acc10_count: 0,
            acc60_sum: 0.0,
            acc60_count: 0,
        }
    }

    pub fn push(&mut self, value: f32) {
        let clean = if value.is_finite() { value } else { 0.0 };
        self.sec1.push(clean);

        self.acc10_sum += clean as f64;
        self.acc10_count += 1;
        if self.acc10_count >= 10 {
            let avg10 = (self.acc10_sum / self.acc10_count as f64) as f32;
            self.sec10.push(avg10);
            self.acc10_sum = 0.0;
            self.acc10_count = 0;

            self.acc60_sum += avg10 as f64;
            self.acc60_count += 1;
            if self.acc60_count >= 6 {
                let avg60 = (self.acc60_sum / self.acc60_count as f64) as f32;
                self.sec60.push(avg60);
                self.acc60_sum = 0.0;
                self.acc60_count = 0;
            }
        }
    }

    pub fn buffer(&self, res: TimeResolution) -> &RingBuffer {
        match res {
            TimeResolution::OneSec => &self.sec1,
            TimeResolution::TenSec => &self.sec10,
            TimeResolution::SixtySec => &self.sec60,
        }
    }

    pub fn stats(&self, res: TimeResolution) -> SeriesStats {
        self.buffer(res).stats()
    }

    pub fn latest(&self) -> Option<f32> {
        self.sec1.latest()
    }

    pub fn as_normalized_vec(&self, res: TimeResolution, scale_max: f32) -> Vec<f32> {
        let denom = scale_max.max(1e-4);
        self.buffer(res)
            .as_vec()
            .into_iter()
            .map(|v| (v / denom).clamp(0.0, 1.0))
            .collect()
    }
}

impl Default for MultiResSeries {
    fn default() -> Self {
        Self::new()
    }
}

/// Timestamped scalar sample for tabular CSV/JSON export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryRecord {
    pub timestamp: DateTime<Utc>,
    pub cpu_percent: f32,
    pub cpu_freq_mhz: u32,
    pub load_1m: f32,
    pub mem_percent: f32,
    pub mem_used_mib: f64,
    pub swap_percent: f32,
    pub gpu_util_percent: f32,
    pub gpu_vram_used_mib: u64,
    pub gpu_temp_c: f32,
    pub gpu_power_w: f32,
    pub disk_read_kib_s: f64,
    pub disk_write_kib_s: f64,
    pub net_rx_kib_s: f64,
    pub net_tx_kib_s: f64,
    pub max_thermal_c: f32,
}

/// Aggregated multi-resolution telemetry history for `furryties-monitor`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryHistory {
    /// Normalized 0..1 buffers kept for direct sparkline compatibility.
    pub cpu_total: RingBuffer,
    pub mem_percent: RingBuffer,
    pub gpu_util: RingBuffer,
    pub gpu_temp: RingBuffer,

    /// Multi-resolution physical-unit series.
    pub cpu_pct: MultiResSeries,
    pub mem_pct: MultiResSeries,
    pub swap_pct: MultiResSeries,
    pub gpu_util_pct: MultiResSeries,
    pub gpu_vram_pct: MultiResSeries,
    pub gpu_temp_c: MultiResSeries,
    pub gpu_power_w: MultiResSeries,
    pub disk_read_mbs: MultiResSeries,
    pub disk_write_mbs: MultiResSeries,
    pub net_rx_mbs: MultiResSeries,
    pub net_tx_mbs: MultiResSeries,
    pub thermal_max_c: MultiResSeries,
    pub battery_pct: MultiResSeries,

    /// Per-core CPU usage histories (0..100%).
    pub per_core_cpu: Vec<RingBuffer>,

    /// Recent full tabular records for export.
    records: VecDeque<TelemetryRecord>,

    /// Latest snapshots received across IPC or local sensors.
    pub latest_hardware: Option<HardwareMetrics>,
    pub latest_thermal: Option<ThermalReport>,
    pub latest_disk: Option<DiskReport>,
    pub latest_battery: Option<BatteryMetrics>,
    pub latest_network: Option<NetworkState>,
}

impl TelemetryHistory {
    pub fn new() -> Self {
        Self {
            cpu_total: RingBuffer::new(HISTORY_CAPACITY),
            mem_percent: RingBuffer::new(HISTORY_CAPACITY),
            gpu_util: RingBuffer::new(HISTORY_CAPACITY),
            gpu_temp: RingBuffer::new(HISTORY_CAPACITY),
            cpu_pct: MultiResSeries::new(),
            mem_pct: MultiResSeries::new(),
            swap_pct: MultiResSeries::new(),
            gpu_util_pct: MultiResSeries::new(),
            gpu_vram_pct: MultiResSeries::new(),
            gpu_temp_c: MultiResSeries::new(),
            gpu_power_w: MultiResSeries::new(),
            disk_read_mbs: MultiResSeries::new(),
            disk_write_mbs: MultiResSeries::new(),
            net_rx_mbs: MultiResSeries::new(),
            net_tx_mbs: MultiResSeries::new(),
            thermal_max_c: MultiResSeries::new(),
            battery_pct: MultiResSeries::new(),
            per_core_cpu: Vec::new(),
            records: VecDeque::with_capacity(HISTORY_CAPACITY),
            latest_hardware: None,
            latest_thermal: None,
            latest_disk: None,
            latest_battery: None,
            latest_network: None,
        }
    }

    pub fn sample_count(&self) -> usize {
        self.records.len()
    }

    pub fn records(&self) -> &VecDeque<TelemetryRecord> {
        &self.records
    }

    /// Records a `HardwareMetrics` tick across normalized, multi-res, per-core, and tabular stores.
    pub fn record(&mut self, m: &HardwareMetrics) {
        let cpu = m.cpu.total_usage_percent.clamp(0.0, 100.0);
        let mem = m.memory.usage_percent().clamp(0.0, 100.0);
        let swap = if m.memory.swap_total_kib > 0 {
            ((m.memory.swap_used_kib as f64 / m.memory.swap_total_kib as f64) * 100.0) as f32
        } else {
            0.0
        };
        let gpu_u = m.gpu.utilization_percent.clamp(0.0, 100.0);
        let gpu_vram = if m.gpu.vram_total_mib > 0 {
            ((m.gpu.vram_used_mib as f64 / m.gpu.vram_total_mib as f64) * 100.0) as f32
        } else {
            0.0
        };
        let gpu_t = m.gpu.temperature_c.clamp(0.0, 130.0);
        let disk_r_mbs = (m.memory.disk_read_kib_s / 1024.0).max(0.0) as f32;
        let disk_w_mbs = (m.memory.disk_write_kib_s / 1024.0).max(0.0) as f32;

        self.cpu_total.push(cpu / 100.0);
        self.mem_percent.push(mem / 100.0);
        self.gpu_util.push(gpu_u / 100.0);
        self.gpu_temp.push((gpu_t / 100.0).clamp(0.0, 1.0));

        self.cpu_pct.push(cpu);
        self.mem_pct.push(mem);
        self.swap_pct.push(swap.clamp(0.0, 100.0));
        self.gpu_util_pct.push(gpu_u);
        self.gpu_vram_pct.push(gpu_vram.clamp(0.0, 100.0));
        self.gpu_temp_c.push(gpu_t);
        self.gpu_power_w.push(m.gpu.power_draw_watts.max(0.0));
        self.disk_read_mbs.push(disk_r_mbs);
        self.disk_write_mbs.push(disk_w_mbs);

        if self.per_core_cpu.len() < m.cpu.cores.len() {
            self.per_core_cpu
                .resize_with(m.cpu.cores.len(), || RingBuffer::new(HISTORY_CAPACITY));
        }
        for (idx, core) in m.cpu.cores.iter().enumerate() {
            if let Some(buf) = self.per_core_cpu.get_mut(idx) {
                buf.push(core.usage_percent.clamp(0.0, 100.0));
            }
        }

        let (net_rx_kib_s, net_tx_kib_s) = self
            .latest_network
            .as_ref()
            .map(|n| (n.rx_bytes_s as f64 / 1024.0, n.tx_bytes_s as f64 / 1024.0))
            .unwrap_or((0.0, 0.0));
        let max_thermal_c = self
            .latest_thermal
            .as_ref()
            .map(|t| t.highest_temp_c)
            .unwrap_or(gpu_t);

        if self.records.len() >= HISTORY_CAPACITY {
            self.records.pop_front();
        }
        self.records.push_back(TelemetryRecord {
            timestamp: m.timestamp,
            cpu_percent: cpu,
            cpu_freq_mhz: m.cpu.avg_freq_mhz,
            load_1m: m.cpu.load_avg_1m,
            mem_percent: mem,
            mem_used_mib: m.memory.used_kib as f64 / 1024.0,
            swap_percent: swap,
            gpu_util_percent: gpu_u,
            gpu_vram_used_mib: m.gpu.vram_used_mib,
            gpu_temp_c: gpu_t,
            gpu_power_w: m.gpu.power_draw_watts,
            disk_read_kib_s: m.memory.disk_read_kib_s,
            disk_write_kib_s: m.memory.disk_write_kib_s,
            net_rx_kib_s,
            net_tx_kib_s,
            max_thermal_c,
        });

        self.latest_hardware = Some(m.clone());
    }

    pub fn record_thermal(&mut self, report: ThermalReport) {
        self.thermal_max_c.push(report.highest_temp_c);
        self.latest_thermal = Some(report);
    }

    pub fn record_disk(&mut self, report: DiskReport) {
        self.disk_read_mbs
            .push((report.total_read_kib_s / 1024.0).max(0.0) as f32);
        self.disk_write_mbs
            .push((report.total_write_kib_s / 1024.0).max(0.0) as f32);
        self.latest_disk = Some(report);
    }

    pub fn record_battery(&mut self, battery: BatteryMetrics) {
        if battery.present {
            self.battery_pct
                .push(battery.capacity_percent.clamp(0.0, 100.0));
        }
        self.latest_battery = Some(battery);
    }

    pub fn record_network(&mut self, net: NetworkState) {
        self.net_rx_mbs
            .push((net.rx_bytes_s as f64 / (1024.0 * 1024.0)).max(0.0) as f32);
        self.net_tx_mbs
            .push((net.tx_bytes_s as f64 / (1024.0 * 1024.0)).max(0.0) as f32);
        self.latest_network = Some(net);
    }

    /// Returns true if GPU telemetry appears absent/synthetic (e.g. headless container or no DRM/NVML).
    pub fn is_gpu_fallback(&self) -> bool {
        match &self.latest_hardware {
            None => true,
            Some(hw) => {
                hw.gpu.name.is_empty()
                    || hw.gpu.driver.is_empty()
                    || hw.gpu.driver.eq_ignore_ascii_case("none")
                    || hw.gpu.driver.eq_ignore_ascii_case("fallback")
                    || hw.gpu.vram_total_mib == 0
            }
        }
    }

    /// Returns a list of active anomaly descriptions where z-score exceeds `sigma`.
    pub fn detect_anomalies(&self, sigma: f32) -> Vec<String> {
        let mut out = Vec::new();
        let checks = [
            ("CPU usage", &self.cpu_pct.sec1, "%"),
            ("Memory usage", &self.mem_pct.sec1, "%"),
            ("GPU temperature", &self.gpu_temp_c.sec1, "C"),
            ("Disk write", &self.disk_write_mbs.sec1, "MiB/s"),
            ("Network RX", &self.net_rx_mbs.sec1, "MiB/s"),
        ];
        for (name, buf, unit) in checks {
            if let Some(z) = buf.latest_z_score() {
                if z >= sigma {
                    let latest = buf.latest().unwrap_or(0.0);
                    out.push(format!(
                        "{name} spike detected: {latest:.1}{unit} (z={z:.2})"
                    ));
                }
            }
        }
        out
    }
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self::new()
    }
}
