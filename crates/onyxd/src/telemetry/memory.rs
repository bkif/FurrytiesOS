//! `/proc/meminfo` and `/proc/diskstats` I/O telemetry sampler.

use onyx_ipc::types::MemoryMetrics;
use std::fs;
use std::time::Instant;

/// Stateful memory and block I/O sampler.
pub struct MemorySampler {
    prev_sectors_read: Option<u64>,
    prev_sectors_written: Option<u64>,
    prev_instant: Option<Instant>,
}

impl MemorySampler {
    pub fn new() -> Self {
        Self {
            prev_sectors_read: None,
            prev_sectors_written: None,
            prev_instant: None,
        }
    }

    pub fn sample(&mut self) -> MemoryMetrics {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let (total, avail, swap_total, swap_free) = parse_meminfo(&meminfo);
        let used = total.saturating_sub(avail);
        let swap_used = swap_total.saturating_sub(swap_free);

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
                let dr = sectors_r.saturating_sub(pr) as f64 * 0.5 / dt; // 512B sectors -> KiB
                let dw = sectors_w.saturating_sub(pw) as f64 * 0.5 / dt;
                (dr, dw)
            }
            _ => (0.0, 0.0),
        };

        self.prev_sectors_read = Some(sectors_r);
        self.prev_sectors_written = Some(sectors_w);
        self.prev_instant = Some(now);

        MemoryMetrics {
            total_kib: total,
            available_kib: avail,
            used_kib: used,
            swap_total_kib: swap_total,
            swap_used_kib: swap_used,
            disk_read_kib_s: read_kib_s,
            disk_write_kib_s: write_kib_s,
        }
    }
}

impl Default for MemorySampler {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_meminfo(content: &str) -> (u64, u64, u64, u64) {
    let mut total = 0u64;
    let mut avail = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total = val,
            "MemAvailable:" => avail = val,
            "SwapTotal:" => swap_total = val,
            "SwapFree:" => swap_free = val,
            _ => {}
        }
    }
    (total, avail, swap_total, swap_free)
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
        // Count whole block devices (nvme0n1, sda, vda) and skip partitions/loops.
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
    fn parses_meminfo() {
        let sample = "MemTotal:       16384000 kB\nMemAvailable:    8192000 kB\nSwapTotal: 2048000 kB\nSwapFree: 1024000 kB\n";
        let (t, a, st, sf) = parse_meminfo(sample);
        assert_eq!(t, 16_384_000);
        assert_eq!(a, 8_192_000);
        assert_eq!(st, 2_048_000);
        assert_eq!(sf, 1_024_000);
    }
}
