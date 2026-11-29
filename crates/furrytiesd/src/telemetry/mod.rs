//! Hardware telemetry collectors for CPU, memory/PSI, disk IOPS, network,
//! NVIDIA/DRM GPU, thermal/hwmon fans, battery, and multi-rate aggregation.

pub mod aggregator;
pub mod battery;
pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod thermals;

use crate::telemetry::aggregator::TelemetryAggregator;
use furryties_ipc::types::HardwareMetrics;

/// Backwards-compatible wrapper around [`TelemetryAggregator`] for 1 Hz sampling.
pub struct TelemetryCollector {
    aggregator: TelemetryAggregator,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self {
            aggregator: TelemetryAggregator::default(),
        }
    }

    pub fn sample(&mut self) -> HardwareMetrics {
        self.aggregator.sample_fast()
    }

    pub fn aggregator_mut(&mut self) -> &mut TelemetryAggregator {
        &mut self.aggregator
    }
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}
