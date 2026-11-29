//! Per-block-device `/proc/diskstats` telemetry computing KiB/s throughput,
//! read/write IOPS, weighted queue depth, and average I/O await latency.

use chrono::Utc;
use furryties_ipc::app_types::DiskReport;
use furryties_ipc::metrics_types::DiskDeviceMetrics;
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
struct DiskRawSample {
    reads_completed: u64,
    read_sectors: u64,
    read_time_ms: u64,
    writes_completed: u64,
    write_sectors: u64,
    write_time_ms: u64,
    weighted_io_ms: u64,
    at: Instant,
}

/// Extended per-device IOPS and latency metrics derived from `/proc/diskstats`.
#[derive(Debug, Clone, PartialEq)]
pub struct DiskExtendedMetrics {
    pub base: DiskDeviceMetrics,
    pub read_iops: f64,
    pub write_iops: f64,
    pub avg_await_ms: f64,
    pub queue_depth: f64,
}

/// Stateful per-block-device sampler tracking delta throughput, IOPS, and queue depth.
pub struct DiskSampler {
    prev: HashMap<String, DiskRawSample>,
    last_extended: Vec<DiskExtendedMetrics>,
}

impl DiskSampler {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            last_extended: Vec::new(),
        }
    }

    pub fn sample(&mut self) -> Vec<DiskDeviceMetrics> {
        let raw = fs::read_to_string("/proc/diskstats").unwrap_or_default();
        self.parse_diskstats(&raw)
    }

    pub fn sample_report(&mut self) -> DiskReport {
        let devices = self.sample();
        let total_read_kib_s = devices.iter().map(|d| d.read_kib_s).sum();
        let total_write_kib_s = devices.iter().map(|d| d.write_kib_s).sum();
        DiskReport {
            timestamp: Utc::now(),
            devices,
            total_read_kib_s,
            total_write_kib_s,
        }
    }

    pub fn parse_diskstats(&mut self, content: &str) -> Vec<DiskDeviceMetrics> {
        self.parse_diskstats_at(content, Instant::now())
            .into_iter()
            .map(|e| e.base)
            .collect()
    }

    pub fn parse_diskstats_at(&mut self, content: &str, now: Instant) -> Vec<DiskExtendedMetrics> {
        let mut results = Vec::new();
        for line in content.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 14 {
                continue;
            }
            let dev = cols[2];
            if !is_tracked_block_device(dev) {
                continue;
            }

            let reads_completed = cols[3].parse::<u64>().unwrap_or(0);
            let read_sectors = cols[5].parse::<u64>().unwrap_or(0);
            let read_time_ms = cols[6].parse::<u64>().unwrap_or(0);
            let writes_completed = cols[7].parse::<u64>().unwrap_or(0);
            let write_sectors = cols[9].parse::<u64>().unwrap_or(0);
            let write_time_ms = cols[10].parse::<u64>().unwrap_or(0);
            let in_flight = cols[11].parse::<u64>().unwrap_or(0);
            let weighted_io_ms = cols[13].parse::<u64>().unwrap_or(0);

            let (read_kib_s, write_kib_s, read_iops, write_iops, avg_await_ms, queue_depth) =
                if let Some(prev) = self.prev.get(dev) {
                    let dt = now.duration_since(prev.at).as_secs_f64().max(0.001);
                    let dr_sec = read_sectors.saturating_sub(prev.read_sectors) as f64;
                    let dw_sec = write_sectors.saturating_sub(prev.write_sectors) as f64;
                    let dr_ops = reads_completed.saturating_sub(prev.reads_completed) as f64;
                    let dw_ops = writes_completed.saturating_sub(prev.writes_completed) as f64;
                    let dr_ms = read_time_ms.saturating_sub(prev.read_time_ms) as f64;
                    let dw_ms = write_time_ms.saturating_sub(prev.write_time_ms) as f64;
                    let d_weighted = weighted_io_ms.saturating_sub(prev.weighted_io_ms) as f64;

                    let total_ops = dr_ops + dw_ops;
                    let await_ms = if total_ops > 0.0 {
                        (dr_ms + dw_ms) / total_ops
                    } else {
                        0.0
                    };
                    let qdepth = d_weighted / (dt * 1000.0);

                    (
                        dr_sec * 0.5 / dt,
                        dw_sec * 0.5 / dt,
                        dr_ops / dt,
                        dw_ops / dt,
                        await_ms,
                        qdepth,
                    )
                } else {
                    (0.0, 0.0, 0.0, 0.0, 0.0, in_flight as f64)
                };

            self.prev.insert(
                dev.to_string(),
                DiskRawSample {
                    reads_completed,
                    read_sectors,
                    read_time_ms,
                    writes_completed,
                    write_sectors,
                    write_time_ms,
                    weighted_io_ms,
                    at: now,
                },
            );

            results.push(DiskExtendedMetrics {
                base: DiskDeviceMetrics {
                    device: dev.to_string(),
                    read_kib_s,
                    write_kib_s,
                    in_flight_ios: in_flight,
                },
                read_iops,
                write_iops,
                avg_await_ms,
                queue_depth,
            });
        }
        results.sort_by(|a, b| a.base.device.cmp(&b.base.device));
        self.last_extended = results.clone();
        results
    }

    pub fn last_extended(&self) -> &[DiskExtendedMetrics] {
        &self.last_extended
    }
}

impl Default for DiskSampler {
    fn default() -> Self {
        Self::new()
    }
}

fn is_tracked_block_device(dev: &str) -> bool {
    (dev.starts_with("nvme") && !dev.contains('p'))
        || (dev.starts_with("sd") && dev.len() == 3)
        || (dev.starts_with("vd") && dev.len() == 3)
        || (dev.starts_with("mmcblk") && !dev.contains('p'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn computes_iops_throughput_and_queue_depth() {
        let mut sampler = DiskSampler::new();
        let t0 = Instant::now();
        let s1 = " 259       0 nvme0n1 100 0 2000 50 50 0 1000 25 2 100 100\n";
        let s2 = " 259       0 nvme0n1 300 0 6000 250 150 0 3000 125 4 500 1100\n";
        let _ = sampler.parse_diskstats_at(s1, t0);
        let res = sampler.parse_diskstats_at(s2, t0 + Duration::from_secs(1));
        assert_eq!(res.len(), 1);
        let d = &res[0];
        assert!((d.base.read_kib_s - 2000.0).abs() < 1.0);
        assert!((d.base.write_kib_s - 1000.0).abs() < 1.0);
        assert!((d.read_iops - 200.0).abs() < 1.0);
        assert!((d.write_iops - 100.0).abs() < 1.0);
        assert!((d.avg_await_ms - 1.0).abs() < 0.05);
        assert!((d.queue_depth - 1.0).abs() < 0.05);
    }
}
