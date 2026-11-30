//! Native User Service Supervisor for `furrytiesd`.
//!
//! Monitors core FurrytiesOS desktop services (`furryties-shell`, `furryties-portal`,
//! `pipewire`), restarts crashed services with exponential backoff, applies
//! crash-loop circuit-breaker protection, and exposes live service health snapshots.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

/// Restart policy applied when a supervised service exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestartPolicy {
    Always,
    OnFailure,
    Never,
}

/// Current lifecycle phase of a supervised service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupervisedState {
    Stopped,
    Starting,
    Running,
    BackoffWait,
    CrashLoopPaused,
}

/// Static specification for one supervised FurrytiesOS user service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceSpec {
    pub name: String,
    pub binary: String,
    pub args: Vec<String>,
    pub restart_policy: RestartPolicy,
    pub base_backoff_ms: u64,
    pub max_backoff_ms: u64,
    /// Maximum restarts allowed inside `crash_window_secs` before tripping the circuit breaker.
    pub max_restarts_in_window: u32,
    pub crash_window_secs: i64,
    pub essential: bool,
}

impl ServiceSpec {
    pub fn new(name: impl Into<String>, binary: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            name: name.into(),
            binary: binary.into(),
            args,
            restart_policy: RestartPolicy::OnFailure,
            base_backoff_ms: 400,
            max_backoff_ms: 15_000,
            max_restarts_in_window: 5,
            crash_window_secs: 60,
            essential: true,
        }
    }
}

/// Runtime state and restart history for one supervised service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupervisedService {
    pub spec: ServiceSpec,
    pub state: SupervisedState,
    pub pid: Option<u32>,
    pub consecutive_failures: u32,
    pub total_restarts: u64,
    pub last_exit_code: Option<i32>,
    pub started_at: Option<DateTime<Utc>>,
    pub next_restart_at: Option<DateTime<Utc>>,
    pub recent_failures: Vec<DateTime<Utc>>,
}

impl SupervisedService {
    pub fn new(spec: ServiceSpec) -> Self {
        Self {
            spec,
            state: SupervisedState::Stopped,
            pid: None,
            consecutive_failures: 0,
            total_restarts: 0,
            last_exit_code: None,
            started_at: None,
            next_restart_at: None,
            recent_failures: Vec::new(),
        }
    }

    /// Computes exponential backoff duration capped at `spec.max_backoff_ms`.
    pub fn compute_backoff(&self) -> Duration {
        let exp = self.consecutive_failures.saturating_sub(1).min(8);
        let factor = 1u64.checked_shl(exp).unwrap_or(256);
        let ms = self
            .spec
            .base_backoff_ms
            .saturating_mul(factor)
            .min(self.spec.max_backoff_ms);
        Duration::from_millis(ms)
    }

    pub fn uptime_secs(&self, now: DateTime<Utc>) -> u64 {
        match (self.state, self.started_at) {
            (SupervisedState::Running, Some(start)) => (now - start).num_seconds().max(0) as u64,
            _ => 0,
        }
    }
}

/// Decision returned by [`ServiceSupervisor::on_process_exit`] or [`ServiceSupervisor::poll_due_restarts`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupervisorAction {
    Launch {
        name: String,
        binary: String,
        args: Vec<String>,
    },
    ScheduledBackoff {
        name: String,
        delay_ms: u64,
    },
    TrippedCircuitBreaker {
        name: String,
        failures_in_window: usize,
    },
    LeftStopped {
        name: String,
    },
}

/// Aggregate health report for `furryties-ctl` and `furryties-settings` diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupervisorHealthSummary {
    pub total_services: usize,
    pub running_count: usize,
    pub backoff_count: usize,
    pub crash_loop_count: usize,
    pub total_restarts: u64,
}

/// Deterministic user-session service supervisor owned by `furrytiesd`.
#[derive(Debug, Clone, Default)]
pub struct ServiceSupervisor {
    services: BTreeMap<String, SupervisedService>,
}

impl ServiceSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the default FurrytiesOS desktop service registry (`furryties-shell`,
    /// `furryties-portal`, and `pipewire`).
    pub fn with_default_desktop_services() -> Self {
        let mut sup = Self::new();
        sup.register(ServiceSpec::new(
            "furryties-shell",
            "/usr/local/bin/furryties-shell",
            Vec::new(),
        ));
        sup.register(ServiceSpec::new(
            "furryties-portal",
            "/usr/local/bin/furryties-portal",
            Vec::new(),
        ));
        let mut pw = ServiceSpec::new("pipewire", "/usr/bin/pipewire", Vec::new());
        pw.essential = false;
        sup.register(pw);
        sup
    }

    pub fn register(&mut self, spec: ServiceSpec) {
        let name = spec.name.clone();
        self.services.insert(name, SupervisedService::new(spec));
    }

    pub fn get(&self, name: &str) -> Option<&SupervisedService> {
        self.services.get(name)
    }

    pub fn list(&self) -> Vec<&SupervisedService> {
        self.services.values().collect()
    }

    /// Marks a service as running after spawning its child process.
    pub fn mark_started(&mut self, name: &str, pid: u32, now: DateTime<Utc>) -> bool {
        let Some(svc) = self.services.get_mut(name) else {
            return false;
        };
        svc.state = SupervisedState::Running;
        svc.pid = Some(pid);
        svc.started_at = Some(now);
        svc.next_restart_at = None;
        true
    }

    /// Resets failure streak once a service has remained healthy for at least `stable_secs`.
    pub fn mark_healthy_if_stable(&mut self, now: DateTime<Utc>, stable_secs: u64) {
        for svc in self.services.values_mut() {
            if svc.state == SupervisedState::Running
                && svc.consecutive_failures > 0
                && svc.uptime_secs(now) >= stable_secs
            {
                svc.consecutive_failures = 0;
            }
        }
    }

    /// Records a service exit and computes the next backoff or circuit-breaker action.
    pub fn on_process_exit(
        &mut self,
        name: &str,
        exit_code: i32,
        now: DateTime<Utc>,
    ) -> Option<SupervisorAction> {
        let svc = self.services.get_mut(name)?;
        svc.pid = None;
        svc.last_exit_code = Some(exit_code);
        svc.started_at = None;

        let should_restart = match svc.spec.restart_policy {
            RestartPolicy::Always => true,
            RestartPolicy::OnFailure => exit_code != 0,
            RestartPolicy::Never => false,
        };

        if !should_restart {
            svc.state = SupervisedState::Stopped;
            svc.consecutive_failures = 0;
            return Some(SupervisorAction::LeftStopped {
                name: name.to_string(),
            });
        }

        svc.consecutive_failures = svc.consecutive_failures.saturating_add(1);
        svc.recent_failures.push(now);
        let cutoff = now - chrono::Duration::seconds(svc.spec.crash_window_secs.max(5));
        svc.recent_failures.retain(|ts| *ts >= cutoff);

        if svc.recent_failures.len() as u32 > svc.spec.max_restarts_in_window {
            svc.state = SupervisedState::CrashLoopPaused;
            svc.next_restart_at = None;
            return Some(SupervisorAction::TrippedCircuitBreaker {
                name: name.to_string(),
                failures_in_window: svc.recent_failures.len(),
            });
        }

        let delay = svc.compute_backoff();
        svc.state = SupervisedState::BackoffWait;
        svc.next_restart_at = Some(now + chrono::Duration::milliseconds(delay.as_millis() as i64));
        Some(SupervisorAction::ScheduledBackoff {
            name: name.to_string(),
            delay_ms: delay.as_millis() as u64,
        })
    }

    /// Returns launch actions for all services whose backoff timer has elapsed by `now`.
    pub fn poll_due_restarts(&mut self, now: DateTime<Utc>) -> Vec<SupervisorAction> {
        let mut launches = Vec::new();
        for svc in self.services.values_mut() {
            if svc.state == SupervisedState::BackoffWait {
                if let Some(due) = svc.next_restart_at {
                    if now >= due {
                        svc.state = SupervisedState::Starting;
                        svc.next_restart_at = None;
                        svc.total_restarts += 1;
                        launches.push(SupervisorAction::Launch {
                            name: svc.spec.name.clone(),
                            binary: svc.spec.binary.clone(),
                            args: svc.spec.args.clone(),
                        });
                    }
                }
            }
        }
        launches
    }

    /// Manually resets a crash-looping service so the supervisor can retry it immediately.
    pub fn reset_circuit_breaker(&mut self, name: &str, now: DateTime<Utc>) -> bool {
        let Some(svc) = self.services.get_mut(name) else {
            return false;
        };
        svc.consecutive_failures = 0;
        svc.recent_failures.clear();
        svc.state = SupervisedState::BackoffWait;
        svc.next_restart_at = Some(now);
        true
    }

    pub fn health_summary(&self) -> SupervisorHealthSummary {
        let mut running_count = 0usize;
        let mut backoff_count = 0usize;
        let mut crash_loop_count = 0usize;
        let mut total_restarts = 0u64;
        for svc in self.services.values() {
            total_restarts += svc.total_restarts;
            match svc.state {
                SupervisedState::Running => running_count += 1,
                SupervisedState::BackoffWait => backoff_count += 1,
                SupervisedState::CrashLoopPaused => crash_loop_count += 1,
                SupervisedState::Stopped | SupervisedState::Starting => {}
            }
        }
        SupervisorHealthSummary {
            total_services: self.services.len(),
            running_count,
            backoff_count,
            crash_loop_count,
            total_restarts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_exponential_backoff_and_due_restart() {
        let mut sup = ServiceSupervisor::with_default_desktop_services();
        let t0 = Utc::now();
        assert!(sup.mark_started("furryties-shell", 4120, t0));

        let act1 = sup
            .on_process_exit("furryties-shell", 1, t0 + chrono::Duration::seconds(2))
            .unwrap();
        assert_eq!(
            act1,
            SupervisorAction::ScheduledBackoff {
                name: "furryties-shell".into(),
                delay_ms: 400
            }
        );

        let due_none = sup.poll_due_restarts(t0 + chrono::Duration::milliseconds(2100));
        assert!(due_none.is_empty());

        let due_one = sup.poll_due_restarts(t0 + chrono::Duration::milliseconds(2500));
        assert_eq!(due_one.len(), 1);
        assert!(matches!(
            &due_one[0],
            SupervisorAction::Launch { name, .. } if name == "furryties-shell"
        ));
    }

    #[test]
    fn supervisor_trips_circuit_breaker_on_crash_loop() {
        let mut sup = ServiceSupervisor::new();
        let mut spec = ServiceSpec::new("furryties-portal", "/usr/local/bin/furryties-portal", vec![]);
        spec.max_restarts_in_window = 2;
        sup.register(spec);

        let t0 = Utc::now();
        assert!(matches!(
            sup.on_process_exit("furryties-portal", 139, t0),
            Some(SupervisorAction::ScheduledBackoff { .. })
        ));
        assert!(matches!(
            sup.on_process_exit("furryties-portal", 139, t0 + chrono::Duration::seconds(1)),
            Some(SupervisorAction::ScheduledBackoff { .. })
        ));
        let tripped = sup
            .on_process_exit("furryties-portal", 139, t0 + chrono::Duration::seconds(2))
            .unwrap();
        assert!(matches!(
            tripped,
            SupervisorAction::TrippedCircuitBreaker { failures_in_window: 3, .. }
        ));
        assert_eq!(sup.health_summary().crash_loop_count, 1);

        assert!(sup.reset_circuit_breaker("furryties-portal", t0 + chrono::Duration::seconds(10)));
        assert_eq!(
            sup.poll_due_restarts(t0 + chrono::Duration::seconds(10)).len(),
            1
        );
    }
}
