//! 300-sample ring buffers for CPU, memory, GPU, disk I/O, and network telemetry.

use onyx_ipc::types::HardwareMetrics;
use std::collections::VecDeque;

pub const HISTORY_CAPACITY: usize = 300;

/// Fixed-capacity ring buffer of normalized `f32` samples.
#[derive(Debug, Clone)]
pub struct RingBuffer {
    data: VecDeque<f32>,
    cap: usize,
}

impl RingBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            data: VecDeque::with_capacity(cap),
            cap,
        }
    }

    pub fn push(&mut self, value: f32) {
        if self.data.len() >= self.cap {
            self.data.pop_front();
        }
        self.data.push_back(value);
    }

    pub fn as_vec(&self) -> Vec<f32> {
        self.data.iter().copied().collect()
    }
}

/// Aggregated 300-sample telemetry history for `onyx-monitor`.
pub struct TelemetryHistory {
    pub cpu_total: RingBuffer,
    pub mem_percent: RingBuffer,
    pub gpu_util: RingBuffer,
    pub gpu_temp: RingBuffer,
}

impl TelemetryHistory {
    pub fn new() -> Self {
        Self {
            cpu_total: RingBuffer::new(HISTORY_CAPACITY),
            mem_percent: RingBuffer::new(HISTORY_CAPACITY),
            gpu_util: RingBuffer::new(HISTORY_CAPACITY),
            gpu_temp: RingBuffer::new(HISTORY_CAPACITY),
        }
    }

    pub fn record(&mut self, m: &HardwareMetrics) {
        self.cpu_total.push((m.cpu.total_usage_percent / 100.0).clamp(0.0, 1.0));
        self.mem_percent.push((m.memory.usage_percent() / 100.0).clamp(0.0, 1.0));
        self.gpu_util.push((m.gpu.utilization_percent / 100.0).clamp(0.0, 1.0));
        self.gpu_temp.push((m.gpu.temperature_c / 100.0).clamp(0.0, 1.0));
    }
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self::new()
    }
}
