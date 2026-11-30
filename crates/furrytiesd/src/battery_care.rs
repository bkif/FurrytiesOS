//! Laptop & UPS battery charge-threshold controller and AC/Battery automatic
//! performance profile automation for `furrytiesd`.
//!
//! Reads Linux `/sys/class/power_supply/BAT*` & `AC*` telemetry, validates safe
//! lithium-ion conservation charge thresholds (`start < stop <= 100`), prevents
//! profile flapping with hysteresis, and emits low/critical battery alerts.

use furryties_ipc::types::{NotificationPayload, NotificationUrgency, PerformanceProfile};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Preset lithium-ion longevity mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChargeCareMode {
    /// Full travel range (`95%` start, `100%` stop).
    FullCapacity,
    /// Balanced daily longevity (`75%` start, `80%` stop).
    #[default]
    Balanced80,
    /// Desk-docked conservation (`55%` start, `60%` stop).
    Docked60,
    /// Custom start/stop thresholds.
    Custom { start_pct: u8, stop_pct: u8 },
}

impl ChargeCareMode {
    pub fn thresholds(self) -> (u8, u8) {
        match self {
            Self::FullCapacity => (95, 100),
            Self::Balanced80 => (75, 80),
            Self::Docked60 => (55, 60),
            Self::Custom { start_pct, stop_pct } => {
                let stop = stop_pct.clamp(50, 100);
                let start = start_pct.clamp(40, stop.saturating_sub(5).max(40));
                (start, stop)
            }
        }
    }
}

/// Snapshot of a Linux power supply device from `/sys/class/power_supply/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerSupplySnapshot {
    pub battery_name: String,
    pub on_ac_power: bool,
    pub capacity_percent: u8,
    pub status: String,
    pub power_draw_watts: f32,
    pub cycle_count: Option<u32>,
    pub health_percent: Option<f32>,
}

/// Policy driving automatic AC/Battery profile switching and low-battery warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryCarePolicy {
    pub enabled: bool,
    pub charge_mode: ChargeCareMode,
    pub ac_profile: PerformanceProfile,
    pub battery_profile: PerformanceProfile,
    pub low_battery_pct: u8,
    pub critical_battery_pct: u8,
    /// Number of consecutive ticks on the new power source before switching profiles.
    pub debounce_ticks: u8,
}

impl Default for BatteryCarePolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            charge_mode: ChargeCareMode::Balanced80,
            ac_profile: PerformanceProfile::DevAi,
            battery_profile: PerformanceProfile::Silent,
            low_battery_pct: 20,
            critical_battery_pct: 8,
            debounce_ticks: 2,
        }
    }
}

/// Automated action produced when evaluating a new [`PowerSupplySnapshot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BatteryCareEvent {
    SwitchProfile(PerformanceProfile),
    Notify(NotificationPayload),
}

/// Sysfs write target produced when applying charge thresholds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThresholdWritePlan {
    pub start_path: PathBuf,
    pub start_value: u8,
    pub stop_path: PathBuf,
    pub stop_value: u8,
}

/// Stateful battery care & AC automation controller owned by `furrytiesd`.
#[derive(Debug, Clone)]
pub struct BatteryCareController {
    pub policy: BatteryCarePolicy,
    last_ac_state: Option<bool>,
    pending_ac_state: Option<bool>,
    pending_ticks: u8,
    low_notified: bool,
    critical_notified: bool,
}

impl Default for BatteryCareController {
    fn default() -> Self {
        Self::new(BatteryCarePolicy::default())
    }
}

impl BatteryCareController {
    pub fn new(policy: BatteryCarePolicy) -> Self {
        Self {
            policy,
            last_ac_state: None,
            pending_ac_state: None,
            pending_ticks: 0,
            low_notified: false,
            critical_notified: false,
        }
    }

    /// Evaluates one battery snapshot and emits debounced profile transitions or alerts.
    pub fn evaluate(&mut self, snap: &PowerSupplySnapshot) -> Vec<BatteryCareEvent> {
        let mut events = Vec::new();
        if !self.policy.enabled {
            return events;
        }

        // AC <-> Battery transition with debounce hysteresis.
        match self.last_ac_state {
            None => {
                self.last_ac_state = Some(snap.on_ac_power);
            }
            Some(prev_ac) if prev_ac != snap.on_ac_power => {
                if self.pending_ac_state == Some(snap.on_ac_power) {
                    self.pending_ticks = self.pending_ticks.saturating_add(1);
                } else {
                    self.pending_ac_state = Some(snap.on_ac_power);
                    self.pending_ticks = 1;
                }
                if self.pending_ticks >= self.policy.debounce_ticks.max(1) {
                    self.last_ac_state = Some(snap.on_ac_power);
                    self.pending_ac_state = None;
                    self.pending_ticks = 0;
                    let target = if snap.on_ac_power {
                        self.policy.ac_profile
                    } else {
                        self.policy.battery_profile
                    };
                    events.push(BatteryCareEvent::SwitchProfile(target));
                }
            }
            Some(_) => {
                self.pending_ac_state = None;
                self.pending_ticks = 0;
            }
        }

        // Low and critical battery notification triggers (reset when back on AC or above threshold).
        if snap.on_ac_power || snap.capacity_percent > self.policy.low_battery_pct + 3 {
            self.low_notified = false;
            self.critical_notified = false;
        } else if !snap.on_ac_power {
            if snap.capacity_percent <= self.policy.critical_battery_pct && !self.critical_notified {
                self.critical_notified = true;
                self.low_notified = true;
                let mut notif = NotificationPayload::new(
                    "furrytiesd",
                    format!("Critical Battery ({}%)", snap.capacity_percent),
                    format!(
                        "{} is critically low ({:.1} W draw). Connect AC power immediately.",
                        snap.battery_name, snap.power_draw_watts
                    ),
                );
                notif.urgency = NotificationUrgency::Critical;
                events.push(BatteryCareEvent::Notify(notif));
            } else if snap.capacity_percent <= self.policy.low_battery_pct && !self.low_notified {
                self.low_notified = true;
                let notif = NotificationPayload::new(
                    "furrytiesd",
                    format!("Low Battery ({}%)", snap.capacity_percent),
                    format!(
                        "{} at {}% ({:.1} W). Switched to power-saving guidance.",
                        snap.battery_name, snap.capacity_percent, snap.power_draw_watts
                    ),
                );
                events.push(BatteryCareEvent::Notify(notif));
            }
        }

        events
    }

    /// Builds a validated sysfs write plan for `/sys/class/power_supply/<bat>/charge_control_*`.
    pub fn plan_threshold_writes(&self, power_supply_root: &Path, battery_name: &str) -> ThresholdWritePlan {
        let (start_value, stop_value) = self.policy.charge_mode.thresholds();
        let bat_dir = power_supply_root.join(battery_name);
        ThresholdWritePlan {
            start_path: bat_dir.join("charge_control_start_threshold"),
            start_value,
            stop_path: bat_dir.join("charge_control_end_threshold"),
            stop_value,
        }
    }

    /// Applies the charge thresholds if the kernel exposes writable sysfs threshold files.
    pub fn apply_thresholds_best_effort(
        &self,
        power_supply_root: &Path,
        battery_name: &str,
    ) -> std::io::Result<ThresholdWritePlan> {
        let plan = self.plan_threshold_writes(power_supply_root, battery_name);
        if plan.stop_path.exists() {
            std::fs::write(&plan.stop_path, format!("{}\n", plan.stop_value))?;
        }
        if plan.start_path.exists() {
            std::fs::write(&plan.start_path, format!("{}\n", plan.start_value))?;
        }
        Ok(plan)
    }
}

/// Probes `/sys/class/power_supply` (or a test fixture directory) for the primary battery.
pub fn probe_power_supply(root: &Path) -> Option<PowerSupplySnapshot> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut bat_dir: Option<PathBuf> = None;
    let mut ac_online: Option<bool> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        let ptype = read_trimmed(&path.join("type")).unwrap_or_default();
        if ptype.eq_ignore_ascii_case("Mains") {
            if let Some(online) = read_trimmed(&path.join("online")) {
                ac_online = Some(online == "1");
            }
        } else if ptype.eq_ignore_ascii_case("Battery") && bat_dir.is_none() {
            bat_dir = Some(path);
        }
    }

    let bat = bat_dir?;
    let battery_name = bat
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("BAT0")
        .to_string();
    let capacity_percent = read_trimmed(&bat.join("capacity"))
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(100)
        .min(100);
    let status = read_trimmed(&bat.join("status")).unwrap_or_else(|| "Unknown".into());
    let on_ac_power = ac_online.unwrap_or_else(|| status != "Discharging");
    let power_draw_watts = read_trimmed(&bat.join("power_now"))
        .and_then(|s| s.parse::<f64>().ok())
        .map(|uw| (uw / 1_000_000.0) as f32)
        .unwrap_or(0.0);
    let cycle_count = read_trimmed(&bat.join("cycle_count")).and_then(|s| s.parse::<u32>().ok());

    let energy_full = read_trimmed(&bat.join("energy_full")).and_then(|s| s.parse::<f64>().ok());
    let energy_design =
        read_trimmed(&bat.join("energy_full_design")).and_then(|s| s.parse::<f64>().ok());
    let health_percent = match (energy_full, energy_design) {
        (Some(full), Some(design)) if design > 0.0 => Some(((full / design) * 100.0).clamp(0.0, 100.0) as f32),
        _ => None,
    };

    Some(PowerSupplySnapshot {
        battery_name,
        on_ac_power,
        capacity_percent,
        status,
        power_draw_watts,
        cycle_count,
        health_percent,
    })
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounced_ac_switch_and_low_battery_alerts() {
        let mut ctrl = BatteryCareController::default();
        let ac_snap = PowerSupplySnapshot {
            battery_name: "BAT0".into(),
            on_ac_power: true,
            capacity_percent: 82,
            status: "Charging".into(),
            power_draw_watts: 18.5,
            cycle_count: Some(42),
            health_percent: Some(96.4),
        };
        assert!(ctrl.evaluate(&ac_snap).is_empty());

        let bat_snap = PowerSupplySnapshot {
            on_ac_power: false,
            capacity_percent: 18,
            status: "Discharging".into(),
            ..ac_snap.clone()
        };
        // Tick 1: low battery alert fires, AC switch waits for debounce tick 2
        let ev1 = ctrl.evaluate(&bat_snap);
        assert!(ev1.iter().any(|e| matches!(e, BatteryCareEvent::Notify(_))));
        assert!(!ev1.iter().any(|e| matches!(e, BatteryCareEvent::SwitchProfile(_))));

        // Tick 2: profile switches to Silent, low alert not duplicated
        let ev2 = ctrl.evaluate(&bat_snap);
        assert_eq!(ev2, vec![BatteryCareEvent::SwitchProfile(PerformanceProfile::Silent)]);
    }

    #[test]
    fn custom_charge_thresholds_clamp_safely() {
        let mode = ChargeCareMode::Custom {
            start_pct: 90,
            stop_pct: 80,
        };
        let (start, stop) = mode.thresholds();
        assert_eq!(stop, 80);
        assert!(start <= 75);
    }
}
