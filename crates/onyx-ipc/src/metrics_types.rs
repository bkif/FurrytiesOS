//! Strongly-typed hardware telemetry and thermal/disk/network helper types.

pub use crate::types::{
    CpuCoreMetrics, CpuMetrics, GpuMetrics, HardwareMetrics, MemoryMetrics, PerformanceProfile,
};
use serde::{Deserialize, Serialize};

/// Per-zone thermal sensor reading from `/sys/class/thermal/thermal_zone*`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalZone {
    pub name: String,
    pub zone_type: String,
    pub temp_celsius: f32,
}

/// Per-block-device I/O throughput snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskDeviceMetrics {
    pub device: String,
    pub read_kib_s: f64,
    pub write_kib_s: f64,
    pub in_flight_ios: u64,
}
