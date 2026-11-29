//! Multi-rate telemetry aggregator coordinating fast (1 Hz CPU/RAM/GPU),
//! medium (2 Hz disk/network), and slow (0.2 Hz thermals/battery) sampling
//! tiers with anomaly detection and rolling EMA statistics.

use crate::telemetry::battery::read_battery_metrics;
use crate::telemetry::cpu::{CpuSampler, ExtendedCpuSnapshot};
use crate::telemetry::disk::DiskSampler;
use crate::telemetry::gpu::GpuSampler;
use crate::telemetry::memory::{MemorySampler, PressureStallReport};
use crate::telemetry::network::{NetThroughput, NetworkSampler};
use crate::telemetry::thermals::{collect_thermal_report, DEFAULT_THROTTLE_TEMP_C};
use chrono::Utc;
use furryties_ipc::app_types::{BatteryMetrics, DiskReport, ThermalReport};
use furryties_ipc::types::HardwareMetrics;

/// Telemetry anomaly alert emitted by [`TelemetryAggregator`].
#[derive(Debug, Clone, PartialEq)]
pub enum TelemetryAnomaly {
    ThermalThrottle { highest_temp_c: f32 },
    MemoryPressure { avg10: f32 },
    GpuVramCritical { used_mib: u64, total_mib: u64 },
    LowBattery { capacity_percent: f32 },
}

/// Multi-rate hardware telemetry aggregator owned by `furrytiesd`.
pub struct TelemetryAggregator {
    cpu: CpuSampler,
    memory: MemorySampler,
    gpu: GpuSampler,
    disk: DiskSampler,
    network: NetworkSampler,
    throttle_temp_c: f32,
    last_cpu_ext: ExtendedCpuSnapshot,
    last_thermals: ThermalReport,
    last_disks: Option<DiskReport>,
    last_net: Vec<NetThroughput>,
    last_battery: BatteryMetrics,
}

impl TelemetryAggregator {
    pub fn new(enable_nvidia: bool, throttle_temp_c: f32) -> Self {
        Self {
            cpu: CpuSampler::new(),
            memory: MemorySampler::new(),
            gpu: GpuSampler::with_nvidia(enable_nvidia),
            disk: DiskSampler::new(),
            network: NetworkSampler::new(),
            throttle_temp_c: throttle_temp_c.clamp(60.0, 115.0),
            last_cpu_ext: ExtendedCpuSnapshot::default(),
            last_thermals: ThermalReport::default(),
            last_disks: None,
            last_net: Vec::new(),
            last_battery: BatteryMetrics::default(),
        }
    }

    /// 1 Hz tier: samples CPU, memory, and GPU metrics.
    pub fn sample_fast(&mut self) -> HardwareMetrics {
        let uptime_secs = read_uptime_secs().unwrap_or(0);
        let cpu_ext = self.cpu.sample_extended();
        let cpu_metrics = cpu_ext.metrics.clone();
        self.last_cpu_ext = cpu_ext;
        let mem_metrics = self.memory.sample();
        let gpu_metrics = self.gpu.sample();

        HardwareMetrics {
            timestamp: Utc::now(),
            cpu: cpu_metrics,
            memory: mem_metrics,
            gpu: gpu_metrics,
            uptime_secs,
        }
    }

    /// 2 Hz tier: samples per-block-device disk IOPS/throughput and per-interface net throughput.
    pub fn sample_io(&mut self) -> (DiskReport, Vec<NetThroughput>) {
        let disk_report = self.disk.sample_report();
        let net = self.network.sample();
        self.last_disks = Some(disk_report.clone());
        self.last_net = net.clone();
        (disk_report, net)
    }

    /// 0.2 Hz tier: samples thermal zones, hwmon fan speeds, and battery telemetry.
    pub fn sample_slow(&mut self) -> (ThermalReport, BatteryMetrics) {
        let thermals = collect_thermal_report(self.throttle_temp_c);
        let battery = read_battery_metrics();
        self.last_thermals = thermals.clone();
        self.last_battery = battery.clone();
        (thermals, battery)
    }

    /// Inspects the latest samples across all tiers for system health anomalies.
    pub fn detect_anomalies(&self, metrics: &HardwareMetrics) -> Vec<TelemetryAnomaly> {
        let mut alerts = Vec::new();
        if self.last_thermals.throttling_detected {
            alerts.push(TelemetryAnomaly::ThermalThrottle {
                highest_temp_c: self.last_thermals.highest_temp_c,
            });
        }
        let psi = self.memory.last_psi();
        if psi.is_under_memory_pressure() {
            alerts.push(TelemetryAnomaly::MemoryPressure {
                avg10: psi.memory.some.avg10,
            });
        }
        if metrics.gpu.vram_total_mib > 0 {
            let ratio = metrics.gpu.vram_used_mib as f64 / metrics.gpu.vram_total_mib as f64;
            if ratio >= 0.92 {
                alerts.push(TelemetryAnomaly::GpuVramCritical {
                    used_mib: metrics.gpu.vram_used_mib,
                    total_mib: metrics.gpu.vram_total_mib,
                });
            }
        }
        if self.last_battery.present
            && self.last_battery.status.eq_ignore_ascii_case("Discharging")
            && self.last_battery.capacity_percent <= 12.0
        {
            alerts.push(TelemetryAnomaly::LowBattery {
                capacity_percent: self.last_battery.capacity_percent,
            });
        }
        alerts
    }

    pub fn last_cpu_extended(&self) -> &ExtendedCpuSnapshot {
        &self.last_cpu_ext
    }

    pub fn last_psi(&self) -> PressureStallReport {
        self.memory.last_psi()
    }

    pub fn last_thermals(&self) -> &ThermalReport {
        &self.last_thermals
    }

    pub fn last_battery(&self) -> &BatteryMetrics {
        &self.last_battery
    }
}

impl Default for TelemetryAggregator {
    fn default() -> Self {
        Self::new(true, DEFAULT_THROTTLE_TEMP_C)
    }
}

pub fn read_uptime_secs() -> Option<u64> {
    let raw = std::fs::read_to_string("/proc/uptime").ok()?;
    let first = raw.split_whitespace().next()?;
    first.parse::<f64>().ok().map(|v| v as u64)
}
