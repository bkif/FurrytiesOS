//! Per-device `/proc/diskstats` delta throughput sampler.

use onyx_ipc::metrics_types::DiskDeviceMetrics;
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
struct DiskSample {
    read_sectors: u64,
    write_sectors: u64,
    in_flight: u64,
}

/// Tracks per-block-device read/write KiB/s and in-flight I/O counts.
pub struct DiskSampler {
    prev: HashMap<String, DiskSample>,
    prev_instant: Option<Instant>,
}

impl DiskSampler {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            prev_instant: None,
        }
    }

    pub fn sample(&mut self) -> Vec<DiskDeviceMetrics> {
        let raw = fs::read_to_string("/proc/diskstats").unwrap_or_default();
        self.parse_diskstats(&raw)
    }

    pub fn parse_diskstats(&mut self, content: &str) -> Vec<DiskDeviceMetrics> {
        let now = Instant::now();
        let dt = self
            .prev_instant
            .map(|t| now.duration_since(t).as_secs_f64().max(0.001))
            .unwrap_or(1.0);
        let mut out = Vec::new();
        let mut current = HashMap::new();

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
            let r = cols[5].parse::<u64>().unwrap_or(0);
            let w = cols[9].parse::<u64>().unwrap_or(0);
            let in_flight = cols[11].parse::<u64>().unwrap_or(0);
            let sample = DiskSample {
                read_sectors: r,
                write_sectors: w,
                in_flight,
            };

            let (read_kib_s, write_kib_s) = if let Some(prev) = self.prev.get(dev) {
                (
                    r.saturating_sub(prev.read_sectors) as f64 * 0.5 / dt,
                    w.saturating_sub(prev.write_sectors) as f64 * 0.5 / dt,
                )
            } else {
                (0.0, 0.0)
            };

            out.push(DiskDeviceMetrics {
                device: dev.to_string(),
                read_kib_s,
                write_kib_s,
                in_flight_ios: sample.in_flight,
            });
            current.insert(dev.to_string(), sample);
        }

        self.prev = current;
        self.prev_instant = Some(now);
        out
    }
}

impl Default for DiskSampler {
    fn default() -> Self {
        Self::new()
    }
}
