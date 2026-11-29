//! Threshold-based hardware & process alert engine with hysteresis, sustain
//! duration gating, cooldown suppression, acknowledgement, and IPC notifications.

use chrono::{DateTime, Duration, Utc};
use furryties_ipc::app_types::{BatteryMetrics, ThermalReport};
use furryties_ipc::types::{HardwareMetrics, NotificationPayload, NotificationUrgency};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use uuid::Uuid;

/// Maximum alert log entries retained in memory.
pub const MAX_ALERT_HISTORY: usize = 200;

/// Severity level of an alert rule or triggered event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl AlertSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Critical => "CRIT",
        }
    }

    pub fn to_notification_urgency(self) -> NotificationUrgency {
        match self {
            Self::Info => NotificationUrgency::Low,
            Self::Warning => NotificationUrgency::Normal,
            Self::Critical => NotificationUrgency::Critical,
        }
    }
}

/// Telemetry metric evaluated by an alert rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlertMetric {
    CpuUsagePercent,
    MemoryUsagePercent,
    SwapUsagePercent,
    GpuTemperatureC,
    GpuVramPercent,
    GpuPowerPercent,
    DiskIoMbs,
    ThermalZoneMaxC,
    BatteryLowPercent,
    ZombieProcessCount,
}

impl AlertMetric {
    pub fn label(self) -> &'static str {
        match self {
            Self::CpuUsagePercent => "CPU Usage",
            Self::MemoryUsagePercent => "RAM Usage",
            Self::SwapUsagePercent => "Swap Usage",
            Self::GpuTemperatureC => "GPU Temperature",
            Self::GpuVramPercent => "GPU VRAM",
            Self::GpuPowerPercent => "GPU Power",
            Self::DiskIoMbs => "Disk I/O",
            Self::ThermalZoneMaxC => "Thermal Peak",
            Self::BatteryLowPercent => "Battery Level",
            Self::ZombieProcessCount => "Zombie Processes",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::CpuUsagePercent
            | Self::MemoryUsagePercent
            | Self::SwapUsagePercent
            | Self::GpuVramPercent
            | Self::GpuPowerPercent
            | Self::BatteryLowPercent => "%",
            Self::GpuTemperatureC | Self::ThermalZoneMaxC => "C",
            Self::DiskIoMbs => "MiB/s",
            Self::ZombieProcessCount => "procs",
        }
    }

    /// True if alerting triggers when observed value drops *below* threshold (e.g., low battery).
    pub fn is_lower_bound(self) -> bool {
        matches!(self, Self::BatteryLowPercent)
    }
}

/// Declarative alert rule with hysteresis recovery margin, sustain ticks, and cooldown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertRule {
    pub id: String,
    pub metric: AlertMetric,
    pub severity: AlertSeverity,
    pub threshold: f32,
    /// Recovery margin to prevent flap oscillation (e.g., warn at 85%, recover below 80%).
    pub hysteresis: f32,
    /// Number of consecutive ticks violating the threshold before firing.
    pub sustain_ticks: u32,
    /// Minimum seconds between repeated firing notifications for the same rule.
    pub cooldown_secs: i64,
    pub enabled: bool,
    pub muted: bool,
}

impl AlertRule {
    pub fn is_violated(&self, value: f32) -> bool {
        if self.metric.is_lower_bound() {
            value <= self.threshold
        } else {
            value >= self.threshold
        }
    }

    pub fn is_recovered(&self, value: f32) -> bool {
        if self.metric.is_lower_bound() {
            value >= self.threshold + self.hysteresis
        } else {
            value <= self.threshold - self.hysteresis
        }
    }
}

/// Lifecycle state of an alert event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertState {
    Firing,
    Acknowledged,
    Resolved,
}

/// Recorded alert event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertEvent {
    pub id: Uuid,
    pub rule_id: String,
    pub metric: AlertMetric,
    pub severity: AlertSeverity,
    pub state: AlertState,
    pub observed_value: f32,
    pub threshold: f32,
    pub message: String,
    pub triggered_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

impl AlertEvent {
    pub fn to_notification(&self) -> NotificationPayload {
        NotificationPayload {
            id: self.id,
            app_name: "furryties-monitor".into(),
            title: format!(
                "[{}] {} Alert",
                self.severity.label(),
                self.metric.label()
            ),
            body: self.message.clone(),
            urgency: self.severity.to_notification_urgency(),
            timeout_ms: if self.severity == AlertSeverity::Critical {
                0
            } else {
                7000
            },
            created_at: self.triggered_at,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RuleTracker {
    consecutive_violations: u32,
    active_event_id: Option<Uuid>,
    last_fired_at: Option<DateTime<Utc>>,
}

/// Input sample bundle fed into [`AlertEngine::evaluate`].
#[derive(Debug, Clone, Default)]
pub struct AlertInput<'a> {
    pub hardware: Option<&'a HardwareMetrics>,
    pub thermal: Option<&'a ThermalReport>,
    pub battery: Option<&'a BatteryMetrics>,
    pub zombie_count: usize,
}

/// Stateful alert evaluation engine.
#[derive(Debug, Clone)]
pub struct AlertEngine {
    rules: Vec<AlertRule>,
    trackers: BTreeMap<String, RuleTracker>,
    active: BTreeMap<String, AlertEvent>,
    history: VecDeque<AlertEvent>,
}

impl AlertEngine {
    pub fn with_default_rules() -> Self {
        Self::new(default_alert_rules())
    }

    pub fn new(rules: Vec<AlertRule>) -> Self {
        Self {
            rules,
            trackers: BTreeMap::new(),
            active: BTreeMap::new(),
            history: VecDeque::with_capacity(MAX_ALERT_HISTORY),
        }
    }

    pub fn rules(&self) -> &[AlertRule] {
        &self.rules
    }

    pub fn rules_mut(&mut self) -> &mut Vec<AlertRule> {
        &mut self.rules
    }

    pub fn active_alerts(&self) -> Vec<&AlertEvent> {
        let mut list: Vec<_> = self.active.values().collect();
        list.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then_with(|| b.triggered_at.cmp(&a.triggered_at))
        });
        list
    }

    pub fn history(&self) -> &VecDeque<AlertEvent> {
        &self.history
    }

    pub fn acknowledge(&mut self, event_id: Uuid) -> bool {
        let mut matched = false;
        for ev in self.active.values_mut() {
            if ev.id == event_id && ev.state == AlertState::Firing {
                ev.state = AlertState::Acknowledged;
                matched = true;
            }
        }
        for ev in &mut self.history {
            if ev.id == event_id && ev.state == AlertState::Firing {
                ev.state = AlertState::Acknowledged;
            }
        }
        matched
    }

    pub fn set_rule_muted(&mut self, rule_id: &str, muted: bool) -> bool {
        if let Some(rule) = self.rules.iter_mut().find(|r| r.id == rule_id) {
            rule.muted = muted;
            return true;
        }
        false
    }

    /// Evaluates all enabled rules against `input` at timestamp `now`.
    /// Returns newly triggered (non-muted) alert events ready for IPC notification dispatch.
    pub fn evaluate(&mut self, input: &AlertInput<'_>, now: DateTime<Utc>) -> Vec<AlertEvent> {
        let mut newly_fired = Vec::new();
        let rules_snapshot = self.rules.clone();

        for rule in &rules_snapshot {
            if !rule.enabled {
                continue;
            }
            let Some(observed) = extract_metric(rule.metric, input) else {
                continue;
            };
            let tracker = self.trackers.entry(rule.id.clone()).or_default();

            if let Some(active_ev) = self.active.get_mut(&rule.id) {
                active_ev.observed_value = observed;
                if rule.is_recovered(observed) {
                    let mut resolved = self.active.remove(&rule.id).unwrap();
                    resolved.state = AlertState::Resolved;
                    resolved.resolved_at = Some(now);
                    tracker.active_event_id = None;
                    tracker.consecutive_violations = 0;
                    self.push_history(resolved);
                }
                continue;
            }

            if rule.is_violated(observed) {
                tracker.consecutive_violations = tracker.consecutive_violations.saturating_add(1);
                let sustained = tracker.consecutive_violations >= rule.sustain_ticks.max(1);
                let cooldown_ok = tracker
                    .last_fired_at
                    .map(|last| now - last >= Duration::seconds(rule.cooldown_secs.max(0)))
                    .unwrap_or(true);

                if sustained && cooldown_ok {
                    let comparator = if rule.metric.is_lower_bound() {
                        "<="
                    } else {
                        ">="
                    };
                    let ev = AlertEvent {
                        id: Uuid::new_v4(),
                        rule_id: rule.id.clone(),
                        metric: rule.metric,
                        severity: rule.severity,
                        state: AlertState::Firing,
                        observed_value: observed,
                        threshold: rule.threshold,
                        message: format!(
                            "{} reached {:.1}{} (threshold {} {:.1}{})",
                            rule.metric.label(),
                            observed,
                            rule.metric.unit(),
                            comparator,
                            rule.threshold,
                            rule.metric.unit()
                        ),
                        triggered_at: now,
                        resolved_at: None,
                    };
                    tracker.active_event_id = Some(ev.id);
                    tracker.last_fired_at = Some(now);
                    self.active.insert(rule.id.clone(), ev.clone());
                    self.push_history(ev.clone());
                    if !rule.muted {
                        newly_fired.push(ev);
                    }
                }
            } else {
                tracker.consecutive_violations = 0;
            }
        }

        newly_fired
    }

    fn push_history(&mut self, ev: AlertEvent) {
        if self.history.len() >= MAX_ALERT_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(ev);
    }
}

impl Default for AlertEngine {
    fn default() -> Self {
        Self::with_default_rules()
    }
}

fn extract_metric(metric: AlertMetric, input: &AlertInput<'_>) -> Option<f32> {
    match metric {
        AlertMetric::CpuUsagePercent => input.hardware.map(|h| h.cpu.total_usage_percent),
        AlertMetric::MemoryUsagePercent => input.hardware.map(|h| h.memory.usage_percent()),
        AlertMetric::SwapUsagePercent => input.hardware.and_then(|h| {
            if h.memory.swap_total_kib == 0 {
                None
            } else {
                Some((h.memory.swap_used_kib as f64 / h.memory.swap_total_kib as f64 * 100.0) as f32)
            }
        }),
        AlertMetric::GpuTemperatureC => input.hardware.and_then(|h| {
            if h.gpu.temperature_c > 0.0 {
                Some(h.gpu.temperature_c)
            } else {
                None
            }
        }),
        AlertMetric::GpuVramPercent => input.hardware.and_then(|h| {
            if h.gpu.vram_total_mib == 0 {
                None
            } else {
                Some((h.gpu.vram_used_mib as f64 / h.gpu.vram_total_mib as f64 * 100.0) as f32)
            }
        }),
        AlertMetric::GpuPowerPercent => input.hardware.and_then(|h| {
            if h.gpu.power_limit_watts <= 0.0 {
                None
            } else {
                Some((h.gpu.power_draw_watts / h.gpu.power_limit_watts) * 100.0)
            }
        }),
        AlertMetric::DiskIoMbs => input.hardware.map(|h| {
            ((h.memory.disk_read_kib_s + h.memory.disk_write_kib_s) / 1024.0) as f32
        }),
        AlertMetric::ThermalZoneMaxC => input.thermal.and_then(|t| {
            if t.zones.is_empty() {
                None
            } else {
                Some(t.highest_temp_c)
            }
        }),
        AlertMetric::BatteryLowPercent => input.battery.and_then(|b| {
            if b.present && b.status.eq_ignore_ascii_case("Discharging") {
                Some(b.capacity_percent)
            } else {
                None
            }
        }),
        AlertMetric::ZombieProcessCount => Some(input.zombie_count as f32),
    }
}

/// Default FurrytiesOS workstation/gaming alert rules.
pub fn default_alert_rules() -> Vec<AlertRule> {
    vec![
        AlertRule {
            id: "cpu-high-warn".into(),
            metric: AlertMetric::CpuUsagePercent,
            severity: AlertSeverity::Warning,
            threshold: 90.0,
            hysteresis: 8.0,
            sustain_ticks: 5,
            cooldown_secs: 60,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "ram-pressure-warn".into(),
            metric: AlertMetric::MemoryUsagePercent,
            severity: AlertSeverity::Warning,
            threshold: 85.0,
            hysteresis: 5.0,
            sustain_ticks: 3,
            cooldown_secs: 60,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "ram-pressure-crit".into(),
            metric: AlertMetric::MemoryUsagePercent,
            severity: AlertSeverity::Critical,
            threshold: 95.0,
            hysteresis: 5.0,
            sustain_ticks: 2,
            cooldown_secs: 30,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "gpu-temp-warn".into(),
            metric: AlertMetric::GpuTemperatureC,
            severity: AlertSeverity::Warning,
            threshold: 82.0,
            hysteresis: 5.0,
            sustain_ticks: 3,
            cooldown_secs: 60,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "gpu-temp-crit".into(),
            metric: AlertMetric::GpuTemperatureC,
            severity: AlertSeverity::Critical,
            threshold: 90.0,
            hysteresis: 5.0,
            sustain_ticks: 2,
            cooldown_secs: 30,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "gpu-vram-high".into(),
            metric: AlertMetric::GpuVramPercent,
            severity: AlertSeverity::Warning,
            threshold: 92.0,
            hysteresis: 6.0,
            sustain_ticks: 3,
            cooldown_secs: 60,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "thermal-throttle-crit".into(),
            metric: AlertMetric::ThermalZoneMaxC,
            severity: AlertSeverity::Critical,
            threshold: 95.0,
            hysteresis: 5.0,
            sustain_ticks: 2,
            cooldown_secs: 30,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "battery-low-warn".into(),
            metric: AlertMetric::BatteryLowPercent,
            severity: AlertSeverity::Warning,
            threshold: 15.0,
            hysteresis: 5.0,
            sustain_ticks: 2,
            cooldown_secs: 180,
            enabled: true,
            muted: false,
        },
        AlertRule {
            id: "zombies-warn".into(),
            metric: AlertMetric::ZombieProcessCount,
            severity: AlertSeverity::Warning,
            threshold: 10.0,
            hysteresis: 3.0,
            sustain_ticks: 3,
            cooldown_secs: 120,
            enabled: true,
            muted: false,
        },
    ]
}
