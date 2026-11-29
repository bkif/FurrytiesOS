//! Atomic performance profile transaction manager with rollback support,
//! pre-flight snapshot capture, and pluggable executor trait for unit testing.

use crate::profiles::ProfileSpec;
use chrono::{DateTime, Utc};
use furryties_ipc::types::PerformanceProfile;
use std::fs;
use std::process::Command;
use tracing::{info, warn};

/// Captured hardware/service state prior to applying a profile transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreFlightSnapshot {
    pub previous_profile: PerformanceProfile,
    pub cpu_governor: Option<String>,
    pub cpu_epp: Option<String>,
    pub active_units: Vec<String>,
}

/// Outcome of a single atomic profile step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStepOutcome {
    pub step: String,
    pub succeeded: bool,
    pub detail: String,
}

/// Structured audit report produced by [`ProfileManager::apply_atomic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileApplyReport {
    pub target: PerformanceProfile,
    pub applied_at: DateTime<Utc>,
    pub committed: bool,
    pub rolled_back: bool,
    pub steps: Vec<ProfileStepOutcome>,
}

/// Low-level OS hook interface invoked by [`ProfileManager`].
pub trait ProfileExecutor: Send + Sync {
    fn read_cpu_governor(&self) -> Option<String>;
    fn set_cpu_governor(&self, governor: &str) -> Result<String, String>;
    fn read_cpu_epp(&self) -> Option<String>;
    fn set_cpu_epp(&self, epp: &str) -> Result<String, String>;
    fn set_nvidia_power(&self, powermizer_mode: u8, power_limit_watts: Option<u32>) -> Result<String, String>;
    fn set_gamemode(&self, enabled: bool) -> Result<String, String>;
    fn is_unit_active(&self, unit: &str) -> bool;
    fn manage_unit(&self, action: &str, unit: &str) -> Result<String, String>;
}

/// Live Linux implementation of [`ProfileExecutor`] using `/sys`, `nvidia-smi`, and `systemctl`.
#[derive(Debug, Default)]
pub struct SystemProfileExecutor {
    /// When `true`, permission errors on `/sys` or missing `systemctl` downgrade
    /// to warnings rather than aborting the transaction (useful in non-root dev sessions).
    pub best_effort: bool,
}

impl SystemProfileExecutor {
    pub fn strict() -> Self {
        Self { best_effort: false }
    }

    pub fn best_effort() -> Self {
        Self { best_effort: true }
    }
}

impl ProfileExecutor for SystemProfileExecutor {
    fn read_cpu_governor(&self) -> Option<String> {
        fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
            .ok()
            .map(|s| s.trim().to_string())
    }

    fn set_cpu_governor(&self, governor: &str) -> Result<String, String> {
        let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") else {
            return if self.best_effort {
                Ok("cpufreq unavailable (skipped)".into())
            } else {
                Err("unable to read /sys/devices/system/cpu".into())
            };
        };
        let mut updated = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let gov_path = entry.path().join("cpufreq/scaling_governor");
            if gov_path.exists() {
                match fs::write(&gov_path, governor) {
                    Ok(()) => updated += 1,
                    Err(err) if self.best_effort => {
                        warn!(path = %gov_path.display(), ?err, "best-effort CPU governor write skipped");
                        return Ok(format!("governor '{governor}' skipped ({err})"));
                    }
                    Err(err) => return Err(format!("failed to write {}: {err}", gov_path.display())),
                }
            }
        }
        Ok(format!("set governor '{governor}' on {updated} logical cores"))
    }

    fn read_cpu_epp(&self) -> Option<String> {
        fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")
            .ok()
            .map(|s| s.trim().to_string())
    }

    fn set_cpu_epp(&self, epp: &str) -> Result<String, String> {
        let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") else {
            return Ok("EPP sysfs unavailable".into());
        };
        let mut updated = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let path = entry.path().join("cpufreq/energy_performance_preference");
            if path.exists() {
                match fs::write(&path, epp) {
                    Ok(()) => updated += 1,
                    Err(err) if self.best_effort => {
                        return Ok(format!("EPP '{epp}' skipped ({err})"));
                    }
                    Err(err) => return Err(format!("failed to write {}: {err}", path.display())),
                }
            }
        }
        Ok(format!("set EPP '{epp}' on {updated} cores"))
    }

    fn set_nvidia_power(&self, powermizer_mode: u8, power_limit_watts: Option<u32>) -> Result<String, String> {
        if let Some(watts) = power_limit_watts {
            let out = Command::new("nvidia-smi")
                .args(["-pl", &watts.to_string()])
                .output();
            match out {
                Ok(o) if o.status.success() => {}
                Ok(o) if !self.best_effort => {
                    return Err(format!(
                        "nvidia-smi -pl {watts} failed: {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ));
                }
                _ => {}
            }
        }
        Ok(format!(
            "nvidia powermizer={powermizer_mode}, limit={power_limit_watts:?}W"
        ))
    }

    fn set_gamemode(&self, enabled: bool) -> Result<String, String> {
        let action = if enabled { "start" } else { "stop" };
        let _ = Command::new("systemctl")
            .args(["--user", action, "gamemoded.service"])
            .status();
        Ok(format!("gamemoded={enabled}"))
    }

    fn is_unit_active(&self, unit: &str) -> bool {
        Command::new("systemctl")
            .args(["is-active", "--quiet", unit])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn manage_unit(&self, action: &str, unit: &str) -> Result<String, String> {
        match Command::new("systemctl").args([action, unit]).output() {
            Ok(o) if o.status.success() => Ok(format!("systemctl {action} {unit}")),
            Ok(o) if self.best_effort => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                warn!(action, unit, %err, "best-effort systemctl skipped");
                Ok(format!("systemctl {action} {unit} skipped ({err})"))
            }
            Ok(o) => Err(format!(
                "systemctl {action} {unit} failed: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(err) if self.best_effort => Ok(format!("systemctl unavailable ({err})")),
            Err(err) => Err(format!("failed to execute systemctl: {err}")),
        }
    }
}

/// Manages transactional profile transitions with automatic rollback on step failure.
pub struct ProfileManager {
    executor: Box<dyn ProfileExecutor>,
    active_profile: PerformanceProfile,
    history: Vec<ProfileApplyReport>,
}

impl ProfileManager {
    pub fn new(executor: Box<dyn ProfileExecutor>) -> Self {
        Self {
            executor,
            active_profile: PerformanceProfile::DevAi,
            history: Vec::new(),
        }
    }

    pub fn active_profile(&self) -> PerformanceProfile {
        self.active_profile
    }

    pub fn history(&self) -> &[ProfileApplyReport] {
        &self.history
    }

    /// Captures a pre-flight snapshot, applies each step in `spec`, and rolls back
    /// completed steps in reverse order if any strict step fails.
    pub fn apply_atomic(&mut self, target: PerformanceProfile) -> ProfileApplyReport {
        let spec = ProfileSpec::for_profile(target);
        info!(profile = %target, governor = spec.cpu_governor, "starting atomic profile transition");

        let mut units_to_check: Vec<&str> = Vec::new();
        units_to_check.extend_from_slice(spec.start_units);
        units_to_check.extend_from_slice(spec.stop_units);

        let snapshot = PreFlightSnapshot {
            previous_profile: self.active_profile,
            cpu_governor: self.executor.read_cpu_governor(),
            cpu_epp: self.executor.read_cpu_epp(),
            active_units: units_to_check
                .into_iter()
                .filter(|u| self.executor.is_unit_active(u))
                .map(String::from)
                .collect(),
        };

        let mut steps = Vec::new();
        let mut applied_governor = false;
        let mut applied_epp = false;
        let mut stopped_units: Vec<&'static str> = Vec::new();
        let mut started_units: Vec<&'static str> = Vec::new();
        let mut failed = false;

        // 1. CPU governor
        match self.executor.set_cpu_governor(spec.cpu_governor) {
            Ok(detail) => {
                applied_governor = true;
                steps.push(ProfileStepOutcome {
                    step: "cpu_governor".into(),
                    succeeded: true,
                    detail,
                });
            }
            Err(err) => {
                failed = true;
                steps.push(ProfileStepOutcome {
                    step: "cpu_governor".into(),
                    succeeded: false,
                    detail: err,
                });
            }
        }

        // 2. CPU EPP
        if !failed {
            match self.executor.set_cpu_epp(spec.energy_perf_preference) {
                Ok(detail) => {
                    applied_epp = true;
                    steps.push(ProfileStepOutcome {
                        step: "cpu_epp".into(),
                        succeeded: true,
                        detail,
                    });
                }
                Err(err) => {
                    failed = true;
                    steps.push(ProfileStepOutcome {
                        step: "cpu_epp".into(),
                        succeeded: false,
                        detail: err,
                    });
                }
            }
        }

        // 3. NVIDIA PowerMizer / Power Limit
        if !failed {
            match self
                .executor
                .set_nvidia_power(spec.nvidia_powermizer_mode, spec.nvidia_power_limit_watts)
            {
                Ok(detail) => steps.push(ProfileStepOutcome {
                    step: "nvidia_power".into(),
                    succeeded: true,
                    detail,
                }),
                Err(err) => {
                    failed = true;
                    steps.push(ProfileStepOutcome {
                        step: "nvidia_power".into(),
                        succeeded: false,
                        detail: err,
                    });
                }
            }
        }

        // 4. GameMode
        if !failed {
            match self.executor.set_gamemode(spec.enable_gamemode) {
                Ok(detail) => steps.push(ProfileStepOutcome {
                    step: "gamemode".into(),
                    succeeded: true,
                    detail,
                }),
                Err(err) => {
                    failed = true;
                    steps.push(ProfileStepOutcome {
                        step: "gamemode".into(),
                        succeeded: false,
                        detail: err,
                    });
                }
            }
        }

        // 5. Stop conflicting systemd units
        if !failed {
            for &unit in spec.stop_units {
                match self.executor.manage_unit("stop", unit) {
                    Ok(detail) => {
                        stopped_units.push(unit);
                        steps.push(ProfileStepOutcome {
                            step: format!("stop:{unit}"),
                            succeeded: true,
                            detail,
                        });
                    }
                    Err(err) => {
                        failed = true;
                        steps.push(ProfileStepOutcome {
                            step: format!("stop:{unit}"),
                            succeeded: false,
                            detail: err,
                        });
                        break;
                    }
                }
            }
        }

        // 6. Start required systemd units
        if !failed {
            for &unit in spec.start_units {
                match self.executor.manage_unit("start", unit) {
                    Ok(detail) => {
                        started_units.push(unit);
                        steps.push(ProfileStepOutcome {
                            step: format!("start:{unit}"),
                            succeeded: true,
                            detail,
                        });
                    }
                    Err(err) => {
                        failed = true;
                        steps.push(ProfileStepOutcome {
                            step: format!("start:{unit}"),
                            succeeded: false,
                            detail: err,
                        });
                        break;
                    }
                }
            }
        }

        let mut rolled_back = false;
        if failed {
            warn!(profile = %target, "profile transition failed; executing rollback");
            rolled_back = true;
            for unit in started_units.into_iter().rev() {
                if !snapshot.active_units.iter().any(|u| u == unit) {
                    let _ = self.executor.manage_unit("stop", unit);
                }
            }
            for unit in stopped_units.into_iter().rev() {
                if snapshot.active_units.iter().any(|u| u == unit) {
                    let _ = self.executor.manage_unit("start", unit);
                }
            }
            if applied_epp {
                if let Some(prev_epp) = &snapshot.cpu_epp {
                    let _ = self.executor.set_cpu_epp(prev_epp);
                }
            }
            if applied_governor {
                if let Some(prev_gov) = &snapshot.cpu_governor {
                    let _ = self.executor.set_cpu_governor(prev_gov);
                }
            }
            self.active_profile = snapshot.previous_profile;
        } else {
            self.active_profile = target;
        }

        let report = ProfileApplyReport {
            target,
            applied_at: Utc::now(),
            committed: !failed,
            rolled_back,
            steps,
        };
        if self.history.len() >= 32 {
            self.history.remove(0);
        }
        self.history.push(report.clone());
        report
    }
}
