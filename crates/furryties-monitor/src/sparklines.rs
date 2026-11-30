//! High-frequency ring-buffered sparkline analytics and multi-core telemetry
//! visualization engine for `furryties-monitor`.
//!
//! Provides:
//! - Fixed-capacity `RingSeries` (default 300 samples = 5 minutes @ 1Hz) with
//!   rolling min/max/mean/stddev/p95/p99 statistics and z-score spike detection
//! - Exponential moving average (EMA) smoothing for noisy power/disk/network rates
//! - Unicode block sparkline formatter (`▁▂▃▄▅▆▇█`) for compact CLI/TopBar readouts
//! - Normalized `[0.0..=1.0]` polyline vertex generator for `furryties-ui` GPU charts
//! - `MultiCoreSparklineDeck` tracking total CPU, per-core CPU, RAM, GPU, thermals,
//!   disk I/O, and network throughput simultaneously

use furryties_ipc::types::HardwareMetrics;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Default history capacity (5 minutes at 1 Hz sampling).
pub const DEFAULT_SPARKLINE_CAPACITY: usize = 300;

/// Unicode vertical eighth-block characters ordered from lowest to highest.
const SPARK_BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Summary statistics computed over a [`RingSeries`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SeriesStats {
    pub count: usize,
    pub latest: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub stddev: f64,
    pub p95: f64,
    pub p99: f64,
    pub delta_last: f64,
}

impl Default for SeriesStats {
    fn default() -> Self {
        Self {
            count: 0,
            latest: 0.0,
            min: 0.0,
            max: 0.0,
            mean: 0.0,
            stddev: 0.0,
            p95: 0.0,
            p99: 0.0,
            delta_last: 0.0,
        }
    }
}

/// Fixed-capacity ring buffer of scalar telemetry samples.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RingSeries {
    pub label: String,
    pub unit: String,
    capacity: usize,
    samples: VecDeque<f64>,
}

impl RingSeries {
    /// Creates a new ring buffer with the given `capacity` (minimum 2).
    pub fn new(label: impl Into<String>, unit: impl Into<String>, capacity: usize) -> Self {
        let cap = capacity.max(2);
        Self {
            label: label.into(),
            unit: unit.into(),
            capacity: cap,
            samples: VecDeque::with_capacity(cap),
        }
    }

    /// Creates a ring buffer with [`DEFAULT_SPARKLINE_CAPACITY`] samples.
    pub fn with_default_capacity(label: impl Into<String>, unit: impl Into<String>) -> Self {
        Self::new(label, unit, DEFAULT_SPARKLINE_CAPACITY)
    }

    /// Pushes a finite sample into the ring buffer, evicting the oldest sample when full.
    /// Non-finite inputs (`NaN`/`inf`) are ignored to keep downstream stats clean.
    pub fn push(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        if self.samples.len() >= self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn latest(&self) -> Option<f64> {
        self.samples.back().copied()
    }

    pub fn as_vec(&self) -> Vec<f64> {
        self.samples.iter().copied().collect()
    }

    /// Computes min, max, arithmetic mean, population stddev, p95, p99, and last delta.
    pub fn stats(&self) -> SeriesStats {
        let n = self.samples.len();
        if n == 0 {
            return SeriesStats::default();
        }

        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut sum = 0.0f64;
        for &v in &self.samples {
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
            sum += v;
        }
        let mean = sum / (n as f64);

        let mut var_sum = 0.0f64;
        for &v in &self.samples {
            let d = v - mean;
            var_sum += d * d;
        }
        let stddev = (var_sum / (n as f64)).sqrt();

        let mut sorted: Vec<f64> = self.samples.iter().copied().collect();
        sorted.sort_by(|a, b| a.total_cmp(b));

        let p95 = percentile_sorted(&sorted, 0.95);
        let p99 = percentile_sorted(&sorted, 0.99);
        let latest = self.samples[n - 1];
        let delta_last = if n >= 2 {
            latest - self.samples[n - 2]
        } else {
            0.0
        };

        SeriesStats {
            count: n,
            latest,
            min,
            max,
            mean,
            stddev,
            p95,
            p99,
            delta_last,
        }
    }

    /// Computes an Exponential Moving Average (EMA) curve with smoothing factor `alpha` in `(0, 1]`.
    pub fn ema_smoothed(&self, alpha: f64) -> Vec<f64> {
        let a = alpha.clamp(0.01, 1.0);
        let mut out = Vec::with_capacity(self.samples.len());
        let mut prev: Option<f64> = None;
        for &v in &self.samples {
            let next = match prev {
                Some(p) => a * v + (1.0 - a) * p,
                None => v,
            };
            prev = Some(next);
            out.push(next);
        }
        out
    }

    /// Returns `true` if the most recent sample exceeds `mean + sigma_threshold * stddev`
    /// over the preceding history (requires at least 6 samples).
    pub fn detect_spike(&self, sigma_threshold: f64) -> bool {
        let n = self.samples.len();
        if n < 6 {
            return false;
        }
        let latest = self.samples[n - 1];
        let baseline_n = (n - 1) as f64;
        let mean: f64 = self.samples.iter().take(n - 1).sum::<f64>() / baseline_n;
        let var: f64 = self
            .samples
            .iter()
            .take(n - 1)
            .map(|&v| {
                let d = v - mean;
                d * d
            })
            .sum::<f64>()
            / baseline_n;
        let std = var.sqrt();
        if std <= 1e-6 {
            return (latest - mean).abs() > 1e-3 && latest > mean;
        }
        latest > mean + sigma_threshold.max(0.5) * std
    }

    /// Renders a fixed-width Unicode sparkline (`▁▂▃▄▅▆▇█`), resampling cleanly via
    /// peak-preserving bucket aggregation when `samples.len() > width`.
    pub fn render_unicode_sparkline(
        &self,
        width: usize,
        fixed_bounds: Option<(f64, f64)>,
    ) -> String {
        if width == 0 {
            return String::new();
        }
        if self.samples.is_empty() {
            return " ".repeat(width);
        }

        let buckets = downsample_peak_buckets(&self.samples, width);
        let (lo, hi) = resolve_bounds(&buckets, fixed_bounds);
        let span = (hi - lo).max(1e-9);

        let mut out = String::with_capacity(width * 3);
        let pad = width.saturating_sub(buckets.len());
        for _ in 0..pad {
            out.push(' ');
        }
        for v in buckets {
            let norm = ((v - lo) / span).clamp(0.0, 1.0);
            let idx = ((norm * 7.0).round() as usize).min(7);
            out.push(SPARK_BLOCKS[idx]);
        }
        out
    }

    /// Generates normalized `[x, y]` polyline vertices in `0.0..=1.0` screen-chart coordinates
    /// (`y = 0.0` at bottom, `y = 1.0` at top) for `furryties-ui` vector/shader rendering.
    pub fn to_normalized_polyline(
        &self,
        max_points: usize,
        fixed_bounds: Option<(f64, f64)>,
    ) -> Vec<[f32; 2]> {
        if self.samples.is_empty() || max_points == 0 {
            return Vec::new();
        }
        let buckets = downsample_peak_buckets(&self.samples, max_points.max(2));
        let (lo, hi) = resolve_bounds(&buckets, fixed_bounds);
        let span = (hi - lo).max(1e-9);
        let denom = (buckets.len().saturating_sub(1)).max(1) as f32;

        buckets
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = if buckets.len() == 1 {
                    1.0
                } else {
                    (i as f32) / denom
                };
                let y = (((v - lo) / span).clamp(0.0, 1.0)) as f32;
                [x, y]
            })
            .collect()
    }
}

/// Complete multi-channel sparkline deck for `furryties-monitor` live overview charts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiCoreSparklineDeck {
    pub capacity: usize,
    pub cpu_total: RingSeries,
    pub per_core: Vec<RingSeries>,
    pub ram_percent: RingSeries,
    pub gpu_percent: RingSeries,
    pub gpu_temp_c: RingSeries,
    pub disk_read_kib_s: RingSeries,
    pub disk_write_kib_s: RingSeries,
    pub net_rx_kib_s: RingSeries,
    pub net_tx_kib_s: RingSeries,
}

impl Default for MultiCoreSparklineDeck {
    fn default() -> Self {
        Self::new(DEFAULT_SPARKLINE_CAPACITY)
    }
}

impl MultiCoreSparklineDeck {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(2);
        Self {
            capacity: cap,
            cpu_total: RingSeries::new("CPU", "%", cap),
            per_core: Vec::new(),
            ram_percent: RingSeries::new("RAM", "%", cap),
            gpu_percent: RingSeries::new("GPU", "%", cap),
            gpu_temp_c: RingSeries::new("GPU Temp", "°C", cap),
            disk_read_kib_s: RingSeries::new("Disk R", "KiB/s", cap),
            disk_write_kib_s: RingSeries::new("Disk W", "KiB/s", cap),
            net_rx_kib_s: RingSeries::new("Net RX", "KiB/s", cap),
            net_tx_kib_s: RingSeries::new("Net TX", "KiB/s", cap),
        }
    }

    /// Appends one `HardwareMetrics` telemetry snapshot across all channels and dynamically
    /// resizes `per_core` to match the machine's logical core count.
    pub fn ingest_hardware(&mut self, hw: &HardwareMetrics) {
        self.cpu_total.push(f64::from(hw.cpu.total_usage_percent));
        if self.per_core.len() < hw.cpu.cores.len() {
            for idx in self.per_core.len()..hw.cpu.cores.len() {
                self.per_core
                    .push(RingSeries::new(format!("Core {idx}"), "%", self.capacity));
            }
        }
        for core in &hw.cpu.cores {
            if let Some(series) = self.per_core.get_mut(core.core_id) {
                series.push(f64::from(core.usage_percent));
            }
        }
        self.ram_percent.push(f64::from(hw.memory.usage_percent()));
        self.gpu_percent.push(f64::from(hw.gpu.utilization_percent));
        self.gpu_temp_c.push(f64::from(hw.gpu.temperature_c));
        self.disk_read_kib_s.push(hw.memory.disk_read_kib_s);
        self.disk_write_kib_s.push(hw.memory.disk_write_kib_s);
    }

    /// Appends network RX/TX byte rates (converted to KiB/s).
    pub fn ingest_network(&mut self, rx_bytes_s: u64, tx_bytes_s: u64) {
        self.net_rx_kib_s.push((rx_bytes_s as f64) / 1024.0);
        self.net_tx_kib_s.push((tx_bytes_s as f64) / 1024.0);
    }

    /// Returns `(core_index, latest_percent)` for the highest-loaded logical CPU core.
    pub fn hottest_core(&self) -> Option<(usize, f64)> {
        self.per_core
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.latest().map(|v| (i, v)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Formats a multi-line compact dashboard readout using Unicode sparklines.
    pub fn render_summary_lines(&self, spark_width: usize) -> Vec<String> {
        let mut lines = Vec::with_capacity(6);
        let cpu = self.cpu_total.stats();
        lines.push(format!(
            "CPU  {:5.1}% [p95 {:5.1}%] {}",
            cpu.latest,
            cpu.p95,
            self.cpu_total
                .render_unicode_sparkline(spark_width, Some((0.0, 100.0)))
        ));
        let ram = self.ram_percent.stats();
        lines.push(format!(
            "RAM  {:5.1}% [max {:5.1}%] {}",
            ram.latest,
            ram.max,
            self.ram_percent
                .render_unicode_sparkline(spark_width, Some((0.0, 100.0)))
        ));
        let gpu = self.gpu_percent.stats();
        let temp = self.gpu_temp_c.latest().unwrap_or(0.0);
        lines.push(format!(
            "GPU  {:5.1}% [{:4.0}°C]     {}",
            gpu.latest,
            temp,
            self.gpu_percent
                .render_unicode_sparkline(spark_width, Some((0.0, 100.0)))
        ));
        let rx = self.net_rx_kib_s.stats();
        let tx = self.net_tx_kib_s.stats();
        lines.push(format!(
            "NET  ↓{:6.1} ↑{:6.1} KiB/s {}",
            rx.latest,
            tx.latest,
            self.net_rx_kib_s.render_unicode_sparkline(spark_width, None)
        ));
        lines
    }
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

fn downsample_peak_buckets(samples: &VecDeque<f64>, target_len: usize) -> Vec<f64> {
    let n = samples.len();
    if n <= target_len {
        return samples.iter().copied().collect();
    }
    let mut out = Vec::with_capacity(target_len);
    for b in 0..target_len {
        let start = b * n / target_len;
        let end = ((b + 1) * n / target_len).max(start + 1).min(n);
        let mut peak = f64::NEG_INFINITY;
        for i in start..end {
            if samples[i] > peak {
                peak = samples[i];
            }
        }
        out.push(peak);
    }
    out
}

fn resolve_bounds(values: &[f64], fixed_bounds: Option<(f64, f64)>) -> (f64, f64) {
    if let Some((lo, hi)) = fixed_bounds {
        return (lo, hi.max(lo + 1e-6));
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &v in values {
        if v < lo {
            lo = v;
        }
        if v > hi {
            hi = v;
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        (0.0, 1.0)
    } else if (hi - lo).abs() < 1e-9 {
        (0.0, hi.max(1.0))
    } else {
        (lo, hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use furryties_ipc::types::{CpuCoreMetrics, CpuMetrics, GpuMetrics, MemoryMetrics};

    #[test]
    fn ring_series_stats_p95_and_unicode_sparkline() {
        let mut series = RingSeries::new("CPU", "%", 10);
        for v in [10.0, 12.0, 11.0, 13.0, 12.0, 11.0, 12.0, 95.0] {
            series.push(v);
        }
        let st = series.stats();
        assert_eq!(st.count, 8);
        assert_eq!(st.min, 10.0);
        assert_eq!(st.max, 95.0);
        assert!(st.p95 > 60.0);
        assert!(series.detect_spike(2.5));

        let spark = series.render_unicode_sparkline(8, Some((0.0, 100.0)));
        assert_eq!(spark.chars().count(), 8);
        assert_eq!(spark.chars().last(), Some('█'));

        let ema = series.ema_smoothed(0.3);
        assert_eq!(ema.len(), 8);
        assert!(ema[7] < 95.0 && ema[7] > 20.0);
    }

    #[test]
    fn multicore_deck_tracks_per_core_and_polylines() {
        let mut deck = MultiCoreSparklineDeck::new(60);
        let mut hw = HardwareMetrics::default();
        hw.cpu = CpuMetrics {
            total_usage_percent: 42.5,
            cores: vec![
                CpuCoreMetrics { core_id: 0, usage_percent: 20.0, freq_mhz: 3600 },
                CpuCoreMetrics { core_id: 1, usage_percent: 88.0, freq_mhz: 4500 },
            ],
            ..Default::default()
        };
        hw.memory = MemoryMetrics {
            total_kib: 16_000_000,
            used_kib: 8_000_000,
            available_kib: 8_000_000,
            ..Default::default()
        };
        hw.gpu = GpuMetrics {
            utilization_percent: 33.0,
            temperature_c: 54.0,
            ..Default::default()
        };

        deck.ingest_hardware(&hw);
        deck.ingest_network(204_800, 102_400);

        assert_eq!(deck.hottest_core(), Some((1, 88.0)));
        let poly = deck.cpu_total.to_normalized_polyline(16, Some((0.0, 100.0)));
        assert_eq!(poly.len(), 1);
        assert!((poly[0][1] - 0.425).abs() < 1e-3);

        let lines = deck.render_summary_lines(12);
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("42.5%"));
        assert!(lines[1].contains("50.0%"));
    }
}
