//! Direct Linux `/proc` and `/sys` hardware telemetry fallback collectors.
//!
//! Used when `furrytiesd` is unavailable or running in standalone/headless diagnostic mode,
//! surfacing explicit [`SensorCollection`] fallback metadata for UI transparency.

use chrono::Utc;
use furryties_ipc::app_types::{BatteryMetrics, DiskReport, FanReading, ThermalReport};
use furryties_ipc::metrics_types::{DiskDeviceMetrics, ThermalZone};
use furryties_ipc::types::{CpuCoreMetrics, CpuMetrics, GpuMetrics, HardwareMetrics, MemoryMetrics};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Raw `/proc/stat` jiffies counters for a CPU aggregate or single core.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuJiffies {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuJiffies {
    pub fn total(self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    pub fn idle_total(self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }

    pub fn usage_percent_since(self, prev: Self) -> f32 {
        let dt = self.total().saturating_sub(prev.total());
        if dt == 0 {
            return 0.0;
        }
        let di = self.idle_total().saturating_sub(prev.idle_total());
        let busy = dt.saturating_sub(di);
        ((busy as f64 / dt as f64) * 100.0).clamp(0.0, 100.0) as f32
    }
}

/// Raw `/proc/diskstats` counters for a single block device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskCounters {
    pub device: String,
    pub reads_completed: u64,
    pub sectors_read: u64,
    pub writes_completed: u64,
    pub sectors_written: u64,
    pub in_flight_ios: u64,
}

/// Raw `/proc/net/dev` counters for a single network interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetInterfaceCounters {
    pub interface: String,
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub rx_errors: u64,
    pub rx_drops: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
    pub tx_errors: u64,
    pub tx_drops: u64,
}

/// Per-interface computed bandwidth and error snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetInterfaceRate {
    pub interface: String,
    pub rx_kib_s: f64,
    pub tx_kib_s: f64,
    pub rx_packets_s: f64,
    pub tx_packets_s: f64,
    pub rx_errors: u64,
    pub tx_errors: u64,
    pub rx_drops: u64,
    pub tx_drops: u64,
    pub is_loopback: bool,
}

/// Combined local telemetry snapshot plus fallback diagnostics.
#[derive(Debug, Clone)]
pub struct LocalSensorSnapshot {
    pub hardware: HardwareMetrics,
    pub thermal: ThermalReport,
    pub disk: DiskReport,
    pub battery: BatteryMetrics,
    pub interfaces: Vec<NetInterfaceRate>,
    pub fallback_reasons: Vec<String>,
}

/// Stateful local procfs/sysfs sampler computing deltas between ticks.
#[derive(Debug, Default)]
pub struct LocalSensorCollector {
    prev_cpu_total: Option<CpuJiffies>,
    prev_cpu_cores: BTreeMap<usize, CpuJiffies>,
    prev_disks: BTreeMap<String, DiskCounters>,
    prev_net: BTreeMap<String, NetInterfaceCounters>,
    last_sample_secs: Option<f64>,
}

impl LocalSensorCollector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Samples live `/proc` and `/sys` filesystems with `elapsed_secs` fallback if first sample.
    pub fn sample_live(&mut self, elapsed_secs: f64) -> LocalSensorSnapshot {
        let dt = elapsed_secs.max(0.1);
        let mut fallback_reasons = Vec::new();

        let stat_raw = fs::read_to_string("/proc/stat").unwrap_or_default();
        let load_raw = fs::read_to_string("/proc/loadavg").unwrap_or_default();
        let mem_raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let uptime_raw = fs::read_to_string("/proc/uptime").unwrap_or_default();
        let disk_raw = fs::read_to_string("/proc/diskstats").unwrap_or_default();
        let net_raw = fs::read_to_string("/proc/net/dev").unwrap_or_default();

        let (total_j, core_map) = parse_proc_stat(&stat_raw);
        let total_usage = self
            .prev_cpu_total
            .map(|p| total_j.usage_percent_since(p))
            .unwrap_or(0.0);
        self.prev_cpu_total = Some(total_j);

        let mut cores = Vec::with_capacity(core_map.len());
        let mut freq_sum: u64 = 0;
        let mut freq_count: u64 = 0;
        for (core_id, jiffies) in core_map {
            let usage = self
                .prev_cpu_cores
                .get(&core_id)
                .map(|p| jiffies.usage_percent_since(*p))
                .unwrap_or(0.0);
            self.prev_cpu_cores.insert(core_id, jiffies);
            let freq_mhz = read_core_freq_mhz(core_id).unwrap_or(0);
            if freq_mhz > 0 {
                freq_sum += freq_mhz as u64;
                freq_count += 1;
            }
            cores.push(CpuCoreMetrics {
                core_id,
                usage_percent: usage,
                freq_mhz,
            });
        }

        let avg_freq_mhz = if freq_count > 0 {
            (freq_sum / freq_count) as u32
        } else {
            0
        };
        let governor = read_cpu_governor().unwrap_or_else(|| "unknown".into());
        let (load_1m, load_5m, load_15m) = parse_loadavg(&load_raw);
        let uptime_secs = parse_uptime_secs(&uptime_raw);

        let mut memory = parse_meminfo(&mem_raw);
        let disk_counters = parse_diskstats(&disk_raw);
        let disk = self.compute_disk_report(&disk_counters, dt);
        memory.disk_read_kib_s = disk.total_read_kib_s;
        memory.disk_write_kib_s = disk.total_write_kib_s;

        let net_counters = parse_net_dev(&net_raw);
        let interfaces = self.compute_net_rates(&net_counters, dt);

        let thermal = collect_thermal_and_fans();
        if thermal.zones.is_empty() {
            fallback_reasons.push("no /sys/class/thermal or hwmon temperature sensors".into());
        }
        let battery = collect_battery();
        let gpu = collect_drm_gpu_fallback(&mut fallback_reasons);

        self.last_sample_secs = Some(dt);

        LocalSensorSnapshot {
            hardware: HardwareMetrics {
                timestamp: Utc::now(),
                cpu: CpuMetrics {
                    total_usage_percent: total_usage,
                    avg_freq_mhz,
                    governor,
                    cores,
                    load_avg_1m: load_1m,
                    load_avg_5m: load_5m,
                    load_avg_15m: load_15m,
                },
                memory,
                gpu,
                uptime_secs,
            },
            thermal,
            disk,
            battery,
            interfaces,
            fallback_reasons,
        }
    }

    pub fn compute_disk_report(&mut self, current: &[DiskCounters], dt_secs: f64) -> DiskReport {
        let dt = dt_secs.max(0.05);
        let mut devices = Vec::new();
        let mut total_r = 0.0;
        let mut total_w = 0.0;
        for c in current {
            if is_partition_device(&c.device) {
                continue;
            }
            let (read_kib_s, write_kib_s) = if let Some(prev) = self.prev_disks.get(&c.device) {
                let dr = c.sectors_read.saturating_sub(prev.sectors_read) as f64 * 0.5 / dt;
                let dw = c.sectors_written.saturating_sub(prev.sectors_written) as f64 * 0.5 / dt;
                (dr, dw)
            } else {
                (0.0, 0.0)
            };
            self.prev_disks.insert(c.device.clone(), c.clone());
            total_r += read_kib_s;
            total_w += write_kib_s;
            devices.push(DiskDeviceMetrics {
                device: c.device.clone(),
                read_kib_s,
                write_kib_s,
                in_flight_ios: c.in_flight_ios,
            });
        }
        DiskReport {
            timestamp: Utc::now(),
            devices,
            total_read_kib_s: total_r,
            total_write_kib_s: total_w,
        }
    }

    pub fn compute_net_rates(
        &mut self,
        current: &[NetInterfaceCounters],
        dt_secs: f64,
    ) -> Vec<NetInterfaceRate> {
        let dt = dt_secs.max(0.05);
        let mut out = Vec::with_capacity(current.len());
        for c in current {
            let (rx_kib_s, tx_kib_s, rx_pps, tx_pps) =
                if let Some(prev) = self.prev_net.get(&c.interface) {
                    (
                        c.rx_bytes.saturating_sub(prev.rx_bytes) as f64 / 1024.0 / dt,
                        c.tx_bytes.saturating_sub(prev.tx_bytes) as f64 / 1024.0 / dt,
                        c.rx_packets.saturating_sub(prev.rx_packets) as f64 / dt,
                        c.tx_packets.saturating_sub(prev.tx_packets) as f64 / dt,
                    )
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };
            self.prev_net.insert(c.interface.clone(), c.clone());
            out.push(NetInterfaceRate {
                interface: c.interface.clone(),
                rx_kib_s,
                tx_kib_s,
                rx_packets_s: rx_pps,
                tx_packets_s: tx_pps,
                rx_errors: c.rx_errors,
                tx_errors: c.tx_errors,
                rx_drops: c.rx_drops,
                tx_drops: c.tx_drops,
                is_loopback: c.interface == "lo",
            });
        }
        out
    }
}

/// Parses `/proc/stat` into aggregate CPU jiffies and per-core jiffies.
pub fn parse_proc_stat(content: &str) -> (CpuJiffies, BTreeMap<usize, CpuJiffies>) {
    let mut total = CpuJiffies::default();
    let mut cores = BTreeMap::new();
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(label) = parts.next() else {
            continue;
        };
        if label == "cpu" {
            total = parse_jiffies_fields(parts);
        } else if let Some(num) = label.strip_prefix("cpu") {
            if let Ok(core_id) = num.parse::<usize>() {
                cores.insert(core_id, parse_jiffies_fields(parts));
            }
        }
    }
    (total, cores)
}

fn parse_jiffies_fields<'a>(mut parts: impl Iterator<Item = &'a str>) -> CpuJiffies {
    let next_u64 = |it: &mut dyn Iterator<Item = &'a str>| -> u64 {
        it.next().and_then(|s| s.parse().ok()).unwrap_or(0)
    };
    CpuJiffies {
        user: next_u64(&mut parts),
        nice: next_u64(&mut parts),
        system: next_u64(&mut parts),
        idle: next_u64(&mut parts),
        iowait: next_u64(&mut parts),
        irq: next_u64(&mut parts),
        softirq: next_u64(&mut parts),
        steal: next_u64(&mut parts),
    }
}

/// Parses `/proc/loadavg` into `(1m, 5m, 15m)`.
pub fn parse_loadavg(content: &str) -> (f32, f32, f32) {
    let mut it = content.split_whitespace();
    let a = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let b = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let c = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (a, b, c)
}

/// Parses `/proc/uptime` into whole uptime seconds.
pub fn parse_uptime_secs(content: &str) -> u64 {
    content
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

/// Parses `/proc/meminfo` into [`MemoryMetrics`].
pub fn parse_meminfo(content: &str) -> MemoryMetrics {
    let mut total = 0u64;
    let mut available = 0u64;
    let mut free = 0u64;
    let mut buffers = 0u64;
    let mut cached = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let val = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        match key {
            "MemTotal:" => total = val,
            "MemAvailable:" => available = val,
            "MemFree:" => free = val,
            "Buffers:" => buffers = val,
            "Cached:" => cached = val,
            "SwapTotal:" => swap_total = val,
            "SwapFree:" => swap_free = val,
            _ => {}
        }
    }

    if available == 0 && total > 0 {
        available = free.saturating_add(buffers).saturating_add(cached).min(total);
    }
    let used = total.saturating_sub(available);
    let swap_used = swap_total.saturating_sub(swap_free);
    MemoryMetrics {
        total_kib: total,
        available_kib: available,
        used_kib: used,
        swap_total_kib: swap_total,
        swap_used_kib: swap_used,
        disk_read_kib_s: 0.0,
        disk_write_kib_s: 0.0,
    }
}

/// Parses `/proc/diskstats` lines into [`DiskCounters`].
pub fn parse_diskstats(content: &str) -> Vec<DiskCounters> {
    let mut out = Vec::new();
    for line in content.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 12 {
            continue;
        }
        let device = cols[2].to_string();
        if device.starts_with("loop") || device.starts_with("ram") {
            continue;
        }
        out.push(DiskCounters {
            device,
            reads_completed: cols[3].parse().unwrap_or(0),
            sectors_read: cols[5].parse().unwrap_or(0),
            writes_completed: cols[7].parse().unwrap_or(0),
            sectors_written: cols[9].parse().unwrap_or(0),
            in_flight_ios: cols[11].parse().unwrap_or(0),
        });
    }
    out
}

/// Returns true if a Linux block device name refers to a partition rather than whole disk.
pub fn is_partition_device(name: &str) -> bool {
    if name.starts_with("nvme") || name.starts_with("mmcblk") {
        if let Some(pos) = name.rfind('p') {
            return pos + 1 < name.len()
                && name[pos + 1..].chars().all(|c| c.is_ascii_digit());
        }
        return false;
    }
    if name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd") {
        return name.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false);
    }
    false
}

/// Parses `/proc/net/dev` into per-interface byte/packet/error counters.
pub fn parse_net_dev(content: &str) -> Vec<NetInterfaceCounters> {
    let mut out = Vec::new();
    for line in content.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() < 12 {
            continue;
        }
        out.push(NetInterfaceCounters {
            interface: iface.trim().to_string(),
            rx_bytes: cols[0].parse().unwrap_or(0),
            rx_packets: cols[1].parse().unwrap_or(0),
            rx_errors: cols[2].parse().unwrap_or(0),
            rx_drops: cols[3].parse().unwrap_or(0),
            tx_bytes: cols[8].parse().unwrap_or(0),
            tx_packets: cols[9].parse().unwrap_or(0),
            tx_errors: cols[10].parse().unwrap_or(0),
            tx_drops: cols[11].parse().unwrap_or(0),
        });
    }
    out
}

fn read_core_freq_mhz(core_id: usize) -> Option<u32> {
    let path = format!("/sys/devices/system/cpu/cpu{core_id}/cpufreq/scaling_cur_freq");
    let khz: u64 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
    Some((khz / 1000) as u32)
}

fn read_cpu_governor() -> Option<String> {
    let path = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn collect_thermal_and_fans() -> ThermalReport {
    let mut zones = Vec::new();
    let mut fans = Vec::new();
    let mut highest = 0.0_f32;

    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let zone_type = fs::read_to_string(entry.path().join("type"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| name.clone());
            if let Ok(raw) = fs::read_to_string(entry.path().join("temp")) {
                if let Ok(millic) = raw.trim().parse::<i64>() {
                    let temp = millic as f32 / 1000.0;
                    if temp > highest {
                        highest = temp;
                    }
                    zones.push(ThermalZone {
                        name,
                        zone_type,
                        temp_celsius: temp,
                    });
                }
            }
        }
    }

    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let chip = fs::read_to_string(dir.join("name"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "hwmon".into());
            for idx in 1..=8 {
                let fan_path = dir.join(format!("fan{idx}_input"));
                if let Ok(raw) = fs::read_to_string(&fan_path) {
                    if let Ok(rpm) = raw.trim().parse::<u32>() {
                        let label = fs::read_to_string(dir.join(format!("fan{idx}_label")))
                            .map(|s| s.trim().to_string())
                            .unwrap_or_else(|_| format!("{chip}-fan{idx}"));
                        let max_rpm = fs::read_to_string(dir.join(format!("fan{idx}_max")))
                            .ok()
                            .and_then(|s| s.trim().parse().ok());
                        fans.push(FanReading {
                            label,
                            rpm,
                            max_rpm,
                            pwm_percent: None,
                        });
                    }
                }
            }
        }
    }

    ThermalReport {
        timestamp: Utc::now(),
        zones,
        fans,
        highest_temp_c: highest,
        throttling_detected: highest >= 95.0,
    }
}

fn collect_battery() -> BatteryMetrics {
    let base = Path::new("/sys/class/power_supply");
    let Ok(entries) = fs::read_dir(base) else {
        return BatteryMetrics::default();
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let kind = fs::read_to_string(dir.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let device_name = entry.file_name().to_string_lossy().to_string();
        let status = fs::read_to_string(dir.join("status"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "Unknown".into());
        let capacity = fs::read_to_string(dir.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .unwrap_or(0.0);
        let power_uw = fs::read_to_string(dir.join("power_now"))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        let voltage_uv = fs::read_to_string(dir.join("voltage_now"))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        let cycle_count = fs::read_to_string(dir.join("cycle_count"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        return BatteryMetrics {
            present: true,
            device_name,
            status,
            capacity_percent: capacity,
            power_watts: (power_uw / 1_000_000.0) as f32,
            voltage_volts: (voltage_uv / 1_000_000.0) as f32,
            time_to_empty_mins: None,
            time_to_full_mins: None,
            cycle_count,
        };
    }
    BatteryMetrics::default()
}

fn collect_drm_gpu_fallback(fallback_reasons: &mut Vec<String>) -> GpuMetrics {
    let card_dir = Path::new("/sys/class/drm/card0/device");
    if !card_dir.exists() {
        fallback_reasons.push("no GPU telemetry backend (NVML / DRM sysfs unavailable)".into());
        return GpuMetrics {
            name: "Unavailable (Fallback)".into(),
            driver: "fallback".into(),
            ..Default::default()
        };
    }
    let util = fs::read_to_string(card_dir.join("gpu_busy_percent"))
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let vram_used = fs::read_to_string(card_dir.join("mem_info_vram_used"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|b| b / (1024 * 1024))
        .unwrap_or(0);
    let vram_total = fs::read_to_string(card_dir.join("mem_info_vram_total"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|b| b / (1024 * 1024))
        .unwrap_or(0);
    GpuMetrics {
        name: "DRM GPU (sysfs)".into(),
        driver: "drm-sysfs".into(),
        utilization_percent: util,
        vram_used_mib: vram_used,
        vram_total_mib: vram_total,
        ..Default::default()
    }
}
