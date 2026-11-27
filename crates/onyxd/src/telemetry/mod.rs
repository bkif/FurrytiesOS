//! Hardware telemetry collectors for CPU, memory/disk, and GPU.

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod thermals;

use crate::telemetry::cpu::CpuSampler;
use crate::telemetry::gpu::GpuSampler;
use crate::telemetry::memory::MemorySampler;
use chrono::Utc;
use onyx_ipc::types::HardwareMetrics;

/// Aggregates all hardware samplers into a single periodic poller.
pub struct TelemetryCollector {
    cpu: CpuSampler,
    memory: MemorySampler,
    gpu: GpuSampler,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self {
            cpu: CpuSampler::new(),
            memory: MemorySampler::new(),
            gpu: GpuSampler::new(),
        }
    }

    pub fn sample(&mut self) -> HardwareMetrics {
        let uptime_secs = read_uptime_secs().unwrap_or(0);
        HardwareMetrics {
            timestamp: Utc::now(),
            cpu: self.cpu.sample(),
            memory: self.memory.sample(),
            gpu: self.gpu.sample(),
            uptime_secs,
        }
    }
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}

fn read_uptime_secs() -> Option<u64> {
    let raw = std::fs::read_to_string("/proc/uptime").ok()?;
    let first = raw.split_whitespace().next()?;
    first.parse::<f64>().ok().map(|v| v as u64)
}
