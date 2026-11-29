//! Safe POSIX signal dispatch with PID-1 / self-protection guardrails,
//! confirmation gating for destructive operations, and batch audit reporting.

use chrono::{DateTime, Utc};
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// POSIX signals exposed in `furryties-monitor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ProcessSignal {
    SigTerm,
    SigKill,
    SigInt,
    SigHup,
    SigStop,
    SigCont,
    SigUsr1,
    SigUsr2,
}

impl ProcessSignal {
    pub fn to_nix(self) -> Signal {
        match self {
            Self::SigTerm => Signal::SIGTERM,
            Self::SigKill => Signal::SIGKILL,
            Self::SigInt => Signal::SIGINT,
            Self::SigHup => Signal::SIGHUP,
            Self::SigStop => Signal::SIGSTOP,
            Self::SigCont => Signal::SIGCONT,
            Self::SigUsr1 => Signal::SIGUSR1,
            Self::SigUsr2 => Signal::SIGUSR2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SigTerm => "SIGTERM (15)",
            Self::SigKill => "SIGKILL (9)",
            Self::SigInt => "SIGINT (2)",
            Self::SigHup => "SIGHUP (1)",
            Self::SigStop => "SIGSTOP (19)",
            Self::SigCont => "SIGCONT (18)",
            Self::SigUsr1 => "SIGUSR1 (10)",
            Self::SigUsr2 => "SIGUSR2 (12)",
        }
    }

    pub fn is_destructive(self) -> bool {
        matches!(self, Self::SigKill | Self::SigTerm | Self::SigStop)
    }
}

/// Guardrail error returned before any OS signal syscall is issued.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SignalGuardrailError {
    #[error("invalid PID {0}: must be a positive process ID")]
    InvalidPid(i32),
    #[error("refusing to signal PID 1 (init/systemd)")]
    ProtectedInitPid,
    #[error("refusing to signal PID 2 (kthreadd)")]
    ProtectedKernelRoot,
    #[error("refusing to signal self (PID {0})")]
    ProtectedSelfPid(i32),
    #[error("signal {signal} to protected process '{name}' (PID {pid}) requires explicit confirmation")]
    ConfirmationRequired {
        pid: i32,
        name: String,
        signal: &'static str,
    },
    #[error("OS signal error for PID {pid}: {message}")]
    OsError { pid: i32, message: String },
}

/// Safety policy controlling which PIDs and process names are protected.
#[derive(Debug, Clone)]
pub struct SignalPolicy {
    pub self_pid: i32,
    pub protected_names: Vec<String>,
    pub allow_confirmed_critical: bool,
}

impl Default for SignalPolicy {
    fn default() -> Self {
        Self {
            self_pid: std::process::id() as i32,
            protected_names: vec![
                "systemd".into(),
                "init".into(),
                "furrytiesd".into(),
                "furryties-compositor".into(),
                "furryties-shell".into(),
                "dbus-daemon".into(),
                "dbus-broker".into(),
            ],
            allow_confirmed_critical: true,
        }
    }
}

impl SignalPolicy {
    /// Validates whether `signal` may be sent to `(pid, process_name)` without issuing a syscall.
    pub fn validate(
        &self,
        pid: i32,
        process_name: Option<&str>,
        signal: ProcessSignal,
        confirmed: bool,
    ) -> Result<(), SignalGuardrailError> {
        if pid <= 0 {
            return Err(SignalGuardrailError::InvalidPid(pid));
        }
        if pid == 1 {
            return Err(SignalGuardrailError::ProtectedInitPid);
        }
        if pid == 2 {
            return Err(SignalGuardrailError::ProtectedKernelRoot);
        }
        if pid == self.self_pid {
            return Err(SignalGuardrailError::ProtectedSelfPid(pid));
        }
        if let Some(name) = process_name {
            let is_protected = self
                .protected_names
                .iter()
                .any(|p| p.eq_ignore_ascii_case(name));
            if is_protected && signal.is_destructive() && (!confirmed || !self.allow_confirmed_critical)
            {
                return Err(SignalGuardrailError::ConfirmationRequired {
                    pid,
                    name: name.to_string(),
                    signal: signal.label(),
                });
            }
        }
        Ok(())
    }
}

/// Audit log entry produced for every dispatched or rejected signal attempt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalAuditEntry {
    pub timestamp: DateTime<Utc>,
    pub pid: i32,
    pub process_name: String,
    pub signal: ProcessSignal,
    pub succeeded: bool,
    pub detail: String,
}

/// Result summary for signaling multiple PIDs in a batch.
#[derive(Debug, Clone, Default)]
pub struct BatchSignalReport {
    pub entries: Vec<SignalAuditEntry>,
    pub succeeded: usize,
    pub failed: usize,
}

/// Validates against `policy` and dispatches a POSIX signal to `pid`.
pub fn send_signal_checked(
    pid: i32,
    process_name: Option<&str>,
    signal: ProcessSignal,
    confirmed: bool,
    policy: &SignalPolicy,
) -> Result<SignalAuditEntry, SignalGuardrailError> {
    policy.validate(pid, process_name, signal, confirmed)?;
    kill(Pid::from_raw(pid), signal.to_nix()).map_err(|e| SignalGuardrailError::OsError {
        pid,
        message: e.to_string(),
    })?;
    Ok(SignalAuditEntry {
        timestamp: Utc::now(),
        pid,
        process_name: process_name.unwrap_or("unknown").to_string(),
        signal,
        succeeded: true,
        detail: format!("sent {} to PID {pid}", signal.label()),
    })
}

/// Dispatches `signal` to a list of `(pid, name)` targets, recording successes and failures.
pub fn send_batch_signals(
    targets: &[(i32, String)],
    signal: ProcessSignal,
    confirmed: bool,
    policy: &SignalPolicy,
) -> BatchSignalReport {
    let mut report = BatchSignalReport::default();
    for (pid, name) in targets {
        match send_signal_checked(*pid, Some(name.as_str()), signal, confirmed, policy) {
            Ok(entry) => {
                report.succeeded += 1;
                report.entries.push(entry);
            }
            Err(err) => {
                report.failed += 1;
                report.entries.push(SignalAuditEntry {
                    timestamp: Utc::now(),
                    pid: *pid,
                    process_name: name.clone(),
                    signal,
                    succeeded: false,
                    detail: err.to_string(),
                });
            }
        }
    }
    report
}

/// Legacy helper preserving compatibility with `send_signal(pid, force_kill)`.
pub fn send_signal(pid: i32, force_kill: bool) -> anyhow::Result<()> {
    let policy = SignalPolicy::default();
    let sig = if force_kill {
        ProcessSignal::SigKill
    } else {
        ProcessSignal::SigTerm
    };
    send_signal_checked(pid, None, sig, true, &policy)?;
    Ok(())
}
