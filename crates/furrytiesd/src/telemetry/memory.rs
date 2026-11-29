//! `/proc/meminfo`, `/proc/diskstats`, and Linux Pressure Stall Information
//! (`/proc/pressure/{cpu,memory,io}`) telemetry parser.

use furryties_ipc::types::MemoryMetrics;
use std::fs;
use std::time::Instant;

/// Detailed `/proc/meminfo` fields in KiB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DetailedMemInfo {
    pub total_kib: u64,
    pub free_kib: u64,
    pub available_kib: u64,
    pub buffers_kib: u64,
    pub cached_kib: u64,
    pub slab_reclaimable_kib: u64,
    pub dirty_kib: u64,
    pub writeback_kib: u64,
    pub swap_total_kib: u64,
    pub swap_free_kib: u64,
    pub shmem_kib: u64,
    pub mapped_kib: u64,
}

impl DetailedMemInfo {
    pub fn used_kib(self) -> u64 {
        self.total_kib.saturating_sub(self.available_kib)
    }

    pub fn swap_used_kib(self) -> u64 {
        self.swap_total_kib.saturating_sub(self.swap_free_kib)
    }

    pub fn page_cache_kib(self) -> u64 {
        self.buffers_kib
            .saturating_add(self.cached_kib)
            .saturating_add(self.slab_reclaimable_kib)
    }
}

/// Linux PSI (Pressure Stall Information) averages for one resource (`some` or `full`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PsiMetric {
    pub avg10: f32,
    pub avg60: f32,
    pub avg300: f32,
    pub total_us: u64,
}

/// Combined `some` and `full` PSI metrics for a single kernel resource.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PsiResource {
    pub some: PsiMetric,
    pub full: PsiMetric,
}

/// System-wide PSI snapshot across CPU, memory, and I/O.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PressureStallReport {
    pub cpu: PsiResource,
    pub memory: PsiResource,
    pub io: PsiResource,
}

impl PressureStallReport {
    /// Returns true when memory or I/O pressure indicates active thrashing.
    pub fn is_under_memory_pressure(&self) -> bool {
        self.memory.some.avg10 >= 25.0 || self.memory.full.avg10 >= 10.0
    }

    pub fn is_under_io_pressure(&self) -> bool {
        self.io.some.avg10 >= 40.0 || self.io.full.avg10 >= 15.0
    }
}

/// Stateful memory, block I/O, and PSI sampler.
pub struct MemorySampler {
    prev_sectors_read: Option<u64>,
    prev_sectors_written: Option<u64>,
    prev_instant: Option<Instant>,
    last_detailed: DetailedMemInfo,
    last_psi: PressureStallReport,
}

impl MemorySampler {
    pub fn new() -> Self {
        Self {
            prev_sectors_read: None,
            prev_sectors_written: None,
            prev_instant: None,
            last_detailed: DetailedMemInfo::default(),
            last_psi: PressureStallReport::default(),
        }
    }

    pub fn sample(&mut self) -> MemoryMetrics {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let detailed = parse_detailed_meminfo(&meminfo);
        self.last_detailed = detailed;

        self.last_psi = read_system_psi();

        let diskstats = fs::read_to_string("/proc/diskstats").unwrap_or_default();
        let (sectors_r, sectors_w) = parse_diskstats(&diskstats);
        let now = Instant::now();

        let (read_kib_s, write_kib_s) = match (
            self.prev_sectors_read,
            self.prev_sectors_written,
            self.prev_instant,
        ) {
            (Some(pr), Some(pw), Some(pt)) => {
                let dt = now.duration_since(pt).as_secs_f64().max(0.001);
                let dr = sectors_r.saturating_sub(pr) as f64 * 0.5 / dt;
                let dw = sectors_w.saturating_sub(pw) as f64 * 0.5 / dt;
                (dr, dw)
            }
            _ => (0.0, 0.0),
        };

        self.prev_sectors_read = Some(sectors_r);
        self.prev_sectors_written = Some(sectors_w);
        self.prev_instant = Some(now);

        MemoryMetrics {
            total_kib: detailed.total_kib,
            available_kib: detailed.available_kib,
            used_kib: detailed.used_kib(),
            swap_total_kib: detailed.swap_total_kib,
            swap_used_kib: detailed.swap_used_kib(),
            disk_read_kib_s: read_kib_s,
            disk_write_kib_s: write_kib_s,
        }
    }

    pub fn last_detailed(&self) -> DetailedMemInfo {
        self.last_detailed
    }

    pub fn last_psi(&self) -> PressureStallReport {
        self.last_psi
    }
}

impl Default for MemorySampler {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_detailed_meminfo(content: &str) -> DetailedMemInfo {
    let mut info = DetailedMemInfo::default();
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => info.total_kib = val,
            "MemFree:" => info.free_kib = val,
            "MemAvailable:" => info.available_kib = val,
            "Buffers:" => info.buffers_kib = val,
            "Cached:" => info.cached_kib = val,
            "SReclaimable:" => info.slab_reclaimable_kib = val,
            "Dirty:" => info.dirty_kib = val,
            "Writeback:" => info.writeback_kib = val,
            "SwapTotal:" => info.swap_total_kib = val,
            "SwapFree:" => info.swap_free_kib = val,
            "Shmem:" => info.shmem_kib = val,
            "Mapped:" => info.mapped_kib = val,
            _ => {}
        }
    }
    if info.available_kib == 0 && info.free_kib > 0 {
        // Fallback for older kernels lacking MemAvailable.
        info.available_kib = info
            .free_kib
            .saturating_add(info.buffers_kib)
            .saturating_add(info.cached_kib);
    }
    info
}

pub fn parse_meminfo(content: &str) -> (u64, u64, u64, u64) {
    let d = parse_detailed_meminfo(content);
    (d.total_kib, d.available_kib, d.swap_total_kib, d.swap_free_kib)
}

pub fn parse_psi_file(content: &str) -> PsiResource {
    let mut res = PsiResource::default();
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(kind) = parts.next() else { continue };
        let mut metric = PsiMetric::default();
        for token in parts {
            if let Some((k, v)) = token.split_once('=') {
                match k {
                    "avg10" => metric.avg10 = v.parse().unwrap_or(0.0),
                    "avg60" => metric.avg60 = v.parse().unwrap_or(0.0),
                    "avg300" => metric.avg300 = v.parse().unwrap_or(0.0),
                    "total" => metric.total_us = v.parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        match kind {
            "some" => res.some = metric,
            "full" => res.full = metric,
            _ => {}
        }
    }
    res
}

pub fn read_system_psi() -> PressureStallReport {
    PressureStallReport {
        cpu: fs::read_to_string("/proc/pressure/cpu")
            .map(|s| parse_psi_file(&s))
            .unwrap_or_default(),
        memory: fs::read_to_string("/proc/pressure/memory")
            .map(|s| parse_psi_file(&s))
            .unwrap_or_default(),
        io: fs::read_to_string("/proc/pressure/io")
            .map(|s| parse_psi_file(&s))
            .unwrap_or_default(),
    }
}

pub fn parse_diskstats(content: &str) -> (u64, u64) {
    let mut read_sectors = 0u64;
    let mut write_sectors = 0u64;

    for line in content.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 14 {
            continue;
        }
        let dev = cols[2];
        let is_whole = (dev.starts_with("sd") && dev.len() == 3)
            || (dev.starts_with("vd") && dev.len() == 3)
            || (dev.starts_with("nvme") && !dev.contains('p'));
        if !is_whole {
            continue;
        }
        if let (Ok(r), Ok(w)) = (cols[5].parse::<u64>(), cols[9].parse::<u64>()) {
            read_sectors = read_sectors.saturating_add(r);
            write_sectors = write_sectors.saturating_add(w);
        }
    }
    (read_sectors, write_sectors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meminfo_and_psi() {
        let sample = "MemTotal: 32768000 kB\nMemFree: 4096000 kB\nMemAvailable: 20480000 kB\nBuffers: 512000 kB\nCached: 8192000 kB\nSReclaimable: 1024000 kB\nSwapTotal: 4096000 kB\nSwapFree: 3072000 kB\n";
        let d = parse_detailed_meminfo(sample);
        assert_eq!(d.used_kib(), 12_288_000);
        assert_eq!(d.page_cache_kib(), 9_728_000);
        assert_eq!(d.swap_used_kib(), 1_024_000);

        let psi_raw = "some avg10=12.50 avg60=4.20 avg300=1.05 total=987654\nfull avg10=3.10 avg60=0.80 avg300=0.10 total=123456\n";
        let psi = parse_psi_file(psi_raw);
        assert!((psi.some.avg10 - 12.5).abs() < 0.01);
        assert_eq!(psi.full.total_us, 123_456);
    }
}
