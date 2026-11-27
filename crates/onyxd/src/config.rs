//! Configuration for `onyxd` loaded from `/etc/onyx/onyxd.json` or defaults.

use onyx_ipc::types::PerformanceProfile;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Runtime configuration for the `onyxd` daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    pub telemetry_interval_ms: u64,
    pub default_profile: PerformanceProfile,
    pub default_seed_hex: String,
    pub dark_mode: bool,
    pub enable_dbus: bool,
    pub enable_nvidia: bool,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            telemetry_interval_ms: 1000,
            default_profile: PerformanceProfile::DevAi,
            default_seed_hex: "#6750A4".into(),
            dark_mode: true,
            enable_dbus: true,
            enable_nvidia: true,
        }
    }
}

impl DaemonConfig {
    pub fn load_or_default(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }
}
