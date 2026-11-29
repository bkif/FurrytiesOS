//! Hot-reloadable configuration for `furrytiesd` loaded from `/etc/furryties/furrytiesd.json`
//! or `~/.config/furryties/furrytiesd.json`, with validation and atomic write-rename save.

use furryties_ipc::types::PerformanceProfile;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Runtime configuration for the `furrytiesd` daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonConfig {
    pub telemetry_interval_ms: u64,
    pub io_interval_ms: u64,
    pub slow_interval_ms: u64,
    pub default_profile: PerformanceProfile,
    pub default_seed_hex: String,
    pub dark_mode: bool,
    pub enable_dbus: bool,
    pub enable_nvidia: bool,
    pub thermal_throttle_c: f32,
    pub best_effort_profiles: bool,
    pub enable_bincode_wire: bool,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            telemetry_interval_ms: 1000,
            io_interval_ms: 500,
            slow_interval_ms: 5000,
            default_profile: PerformanceProfile::DevAi,
            default_seed_hex: "#6750A4".into(),
            dark_mode: true,
            enable_dbus: true,
            enable_nvidia: true,
            thermal_throttle_c: 90.0,
            best_effort_profiles: true,
            enable_bincode_wire: false,
        }
    }
}

impl DaemonConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let mut cfg: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        cfg.sanitize();
        cfg
    }

    /// Clamps intervals and thresholds into safe operational bounds.
    pub fn sanitize(&mut self) {
        self.telemetry_interval_ms = self.telemetry_interval_ms.clamp(250, 10_000);
        self.io_interval_ms = self.io_interval_ms.clamp(250, 10_000);
        self.slow_interval_ms = self.slow_interval_ms.clamp(1_000, 60_000);
        self.thermal_throttle_c = self.thermal_throttle_c.clamp(65.0, 110.0);
        if !self.default_seed_hex.starts_with('#') || self.default_seed_hex.len() != 7 {
            self.default_seed_hex = "#6750A4".into();
        }
    }

    /// Persists the configuration atomically via temporary sibling + rename.
    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let tmp = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp, serialized)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Lightweight mtime-based hot-reload watcher for `DaemonConfig`.
#[derive(Debug, Clone)]
pub struct ConfigWatcher {
    path: PathBuf,
    last_mtime: Option<SystemTime>,
    current: DaemonConfig,
}

impl ConfigWatcher {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let last_mtime = read_mtime(&path);
        let current = DaemonConfig::load_or_default(&path);
        Self {
            path,
            last_mtime,
            current,
        }
    }

    pub fn current(&self) -> &DaemonConfig {
        &self.current
    }

    /// Polls the config file's modification timestamp and reloads if changed.
    pub fn poll_reload(&mut self) -> Option<DaemonConfig> {
        let mtime = read_mtime(&self.path)?;
        if self.last_mtime == Some(mtime) {
            return None;
        }
        let reloaded = DaemonConfig::load_or_default(&self.path);
        self.last_mtime = Some(mtime);
        if reloaded != self.current {
            self.current = reloaded.clone();
            Some(reloaded)
        } else {
            None
        }
    }
}

fn read_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// Resolves the default `furrytiesd` config path checking `FURRYTIESD_CONFIG`,
/// `/etc/furryties/furrytiesd.json`, and `~/.config/furryties/furrytiesd.json`.
pub fn resolve_config_path() -> PathBuf {
    if let Ok(p) = std::env::var("FURRYTIESD_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let etc = PathBuf::from("/etc/furryties/furrytiesd.json");
    if etc.exists() {
        return etc;
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/furryties/furrytiesd.json");
    }
    etc
}
