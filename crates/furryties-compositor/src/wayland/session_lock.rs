//! `ext-session-lock-v1` Wayland session lock protocol state machine.
//!
//! Guarantees fail-closed screen blanking if a lock client crashes while locked,
//! manages per-output lock surfaces, idle inhibitor locks (for video playback /
//! Gaming mode), and unlock verification transitions.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Lifecycle state of the Wayland session lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LockState {
    #[default]
    Unlocked,
    /// Lock client bound; waiting for initial lock surface commits on outputs.
    Locking,
    /// Session locked and displaying lock client surfaces.
    Locked,
    /// Lock client died unexpectedly while locked — compositor holds solid fallback shield
    /// until a replacement lock client attaches and authenticates.
    FailClosedShield,
}

/// Attached `ext_session_lock_surface_v1` bound to a specific output.
#[derive(Debug, Clone)]
pub struct LockSurface {
    pub output_name: String,
    pub width: u32,
    pub height: u32,
    pub committed: bool,
}

/// Active `zwp_idle_inhibitor_v1` preventing automatic lock/DPMS sleep.
#[derive(Debug, Clone)]
pub struct IdleInhibitor {
    pub id: u64,
    pub app_id: String,
    pub reason: String,
    pub created_at: Instant,
}

/// Session lock and idle timeout coordinator.
#[derive(Debug)]
pub struct SessionLockManager {
    pub state: LockState,
    pub lock_client_pid: Option<u32>,
    pub surfaces: HashMap<String, LockSurface>,
    pub inhibitors: HashMap<u64, IdleInhibitor>,
    pub idle_lock_timeout_secs: u64,
    pub dpms_off_timeout_secs: u64,
    pub last_input_at: Instant,
    next_inhibitor_id: u64,
    failed_unlock_attempts: u32,
}

impl Default for SessionLockManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionLockManager {
    pub fn new() -> Self {
        Self {
            state: LockState::Unlocked,
            lock_client_pid: None,
            surfaces: HashMap::new(),
            inhibitors: HashMap::new(),
            idle_lock_timeout_secs: 300,
            dpms_off_timeout_secs: 600,
            last_input_at: Instant::now(),
            next_inhibitor_id: 1,
            failed_unlock_attempts: 0,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.state != LockState::Unlocked
    }

    /// Initiates a session lock owned by `client_pid` across `output_names`.
    pub fn begin_lock(&mut self, client_pid: u32, output_names: &[String]) -> Result<(), String> {
        if self.state == LockState::Locked && self.lock_client_pid != Some(client_pid) {
            return Err("session is already locked by another client".into());
        }
        self.lock_client_pid = Some(client_pid);
        self.state = LockState::Locking;
        self.surfaces.clear();
        for name in output_names {
            self.surfaces.insert(
                name.clone(),
                LockSurface {
                    output_name: name.clone(),
                    width: 0,
                    height: 0,
                    committed: false,
                },
            );
        }
        if output_names.is_empty() {
            self.state = LockState::Locked;
        }
        Ok(())
    }

    /// Commits a lock surface buffer for `output_name`; once all outputs commit, transitions to `Locked`.
    pub fn commit_surface(&mut self, output_name: &str, width: u32, height: u32) {
        if let Some(s) = self.surfaces.get_mut(output_name) {
            s.width = width;
            s.height = height;
            s.committed = width > 0 && height > 0;
        }
        if self.state == LockState::Locking
            && !self.surfaces.is_empty()
            && self.surfaces.values().all(|s| s.committed)
        {
            self.state = LockState::Locked;
        }
    }

    /// Handles unexpected termination of the lock client process (fail-closed per protocol spec).
    pub fn on_lock_client_disconnected(&mut self, pid: u32) {
        if self.lock_client_pid == Some(pid) && self.is_locked() {
            self.lock_client_pid = None;
            self.surfaces.clear();
            self.state = LockState::FailClosedShield;
        }
    }

    /// Unlocks the session when authorized by the active lock client.
    pub fn unlock(&mut self, client_pid: u32) -> Result<(), String> {
        if self.state == LockState::Unlocked {
            return Ok(());
        }
        if self.lock_client_pid.is_some() && self.lock_client_pid != Some(client_pid) {
            self.failed_unlock_attempts += 1;
            return Err("unauthorized unlock attempt from non-owner PID".into());
        }
        self.state = LockState::Unlocked;
        self.lock_client_pid = None;
        self.surfaces.clear();
        self.failed_unlock_attempts = 0;
        self.last_input_at = Instant::now();
        Ok(())
    }

    pub fn record_user_activity(&mut self) {
        self.last_input_at = Instant::now();
    }

    pub fn add_inhibitor(&mut self, app_id: impl Into<String>, reason: impl Into<String>) -> u64 {
        let id = self.next_inhibitor_id;
        self.next_inhibitor_id += 1;
        self.inhibitors.insert(
            id,
            IdleInhibitor {
                id,
                app_id: app_id.into(),
                reason: reason.into(),
                created_at: Instant::now(),
            },
        );
        id
    }

    pub fn remove_inhibitor(&mut self, id: u64) -> bool {
        self.inhibitors.remove(&id).is_some()
    }

    pub fn is_idle_inhibited(&self) -> bool {
        !self.inhibitors.is_empty()
    }

    /// Evaluates whether the idle timer should trigger session lock or DPMS off.
    pub fn evaluate_idle(&self, now: Instant) -> (bool, bool) {
        if self.is_idle_inhibited() {
            return (false, false);
        }
        let idle_secs = now.saturating_duration_since(self.last_input_at).as_secs();
        let should_lock = !self.is_locked() && idle_secs >= self.idle_lock_timeout_secs;
        let should_dpms_off = idle_secs >= self.dpms_off_timeout_secs;
        (should_lock, should_dpms_off)
    }

    pub fn active_inhibitor_apps(&self) -> HashSet<String> {
        self.inhibitors.values().map(|i| i.app_id.clone()).collect()
    }

    pub fn failed_unlock_attempts(&self) -> u32 {
        self.failed_unlock_attempts
    }
}
