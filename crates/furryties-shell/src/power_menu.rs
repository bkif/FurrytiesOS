//! Liquid Glass session power & performance profile overlay for `furryties-shell`.
//!
//! Provides Lock, Suspend, Reboot, Shutdown, and Logout actions with safety
//! countdown confirmations alongside instant `gaming` / `dev-ai` / `silent`
//! performance profile switching.

use furryties_ipc::protocol::{CompositorAction, Request};
use furryties_ipc::types::PerformanceProfile;
use serde::{Deserialize, Serialize};

/// Session power action selectable in [`PowerMenuOverlay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerAction {
    Lock,
    Suspend,
    Reboot,
    Shutdown,
    Logout,
}

impl PowerAction {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Suspend,
        Self::Reboot,
        Self::Shutdown,
        Self::Logout,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock Session",
            Self::Suspend => "Suspend",
            Self::Reboot => "Reboot",
            Self::Shutdown => "Shut Down",
            Self::Logout => "Log Out",
        }
    }

    /// Default confirmation countdown duration in seconds (`0.0` executes immediately).
    pub fn default_countdown_secs(self) -> f32 {
        match self {
            Self::Lock => 0.0,
            Self::Suspend => 2.0,
            Self::Logout => 3.0,
            Self::Reboot | Self::Shutdown => 5.0,
        }
    }
}

/// Concrete command emitted when a power action or profile switch executes.
#[derive(Debug, Clone, PartialEq)]
pub enum PowerMenuCommand {
    CompositorRequest(Request),
    DaemonRequest(Request),
    RunCommand(Vec<String>),
}

/// Active countdown confirmation state for destructive power actions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingPowerCountdown {
    pub action: PowerAction,
    pub total_secs: f32,
    pub remaining_secs: f32,
}

impl PendingPowerCountdown {
    pub fn progress(&self) -> f32 {
        if self.total_secs <= 0.0 {
            return 1.0;
        }
        (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }
}

/// Stateful Liquid Glass power menu & profile switcher overlay.
#[derive(Debug, Clone)]
pub struct PowerMenuOverlay {
    pub visible: bool,
    pub selected_index: usize,
    pub active_profile: PerformanceProfile,
    pub pending: Option<PendingPowerCountdown>,
}

impl Default for PowerMenuOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerMenuOverlay {
    pub fn new() -> Self {
        Self {
            visible: false,
            selected_index: 0,
            active_profile: PerformanceProfile::DevAi,
            pending: None,
        }
    }

    pub fn open(&mut self, current_profile: PerformanceProfile) {
        self.visible = true;
        self.active_profile = current_profile;
        self.pending = None;
    }

    pub fn close(&mut self) {
        self.visible = false;
        self.pending = None;
    }

    pub fn select_next(&mut self) {
        self.selected_index = (self.selected_index + 1) % PowerAction::ALL.len();
    }

    pub fn select_prev(&mut self) {
        self.selected_index = if self.selected_index == 0 {
            PowerAction::ALL.len() - 1
        } else {
            self.selected_index - 1
        };
    }

    pub fn selected_action(&self) -> PowerAction {
        PowerAction::ALL[self.selected_index % PowerAction::ALL.len()]
    }

    /// Arms a power action (starting its confirmation countdown, or firing immediately if 0 s).
    pub fn trigger_action(&mut self, action: PowerAction) -> Option<PowerMenuCommand> {
        let secs = action.default_countdown_secs();
        if secs <= 0.0 {
            self.close();
            return Some(action_to_command(action));
        }
        self.pending = Some(PendingPowerCountdown {
            action,
            total_secs: secs,
            remaining_secs: secs,
        });
        None
    }

    /// Immediately confirms the currently armed countdown action without waiting.
    pub fn confirm_now(&mut self) -> Option<PowerMenuCommand> {
        let pending = self.pending.take()?;
        self.visible = false;
        Some(action_to_command(pending.action))
    }

    /// Cancels an active countdown (or closes the overlay if no countdown is running).
    pub fn cancel(&mut self) {
        if self.pending.is_some() {
            self.pending = None;
        } else {
            self.visible = false;
        }
    }

    /// Advances the confirmation countdown by `dt` seconds, emitting the command at `0.0`.
    pub fn step(&mut self, dt: f32) -> Option<PowerMenuCommand> {
        let pending = self.pending.as_mut()?;
        pending.remaining_secs = (pending.remaining_secs - dt.max(0.0)).max(0.0);
        if pending.remaining_secs <= 0.0 {
            let action = pending.action;
            self.pending = None;
            self.visible = false;
            return Some(action_to_command(action));
        }
        None
    }

    /// Switches system performance profile (`gaming` / `dev-ai` / `silent`) directly from the overlay.
    pub fn select_profile(&mut self, profile: PerformanceProfile) -> PowerMenuCommand {
        self.active_profile = profile;
        PowerMenuCommand::DaemonRequest(Request::SetProfile(profile))
    }

    /// Cycles performance profile (`DevAi -> Gaming -> Silent -> DevAi`).
    pub fn cycle_profile(&mut self) -> PowerMenuCommand {
        let next = match self.active_profile {
            PerformanceProfile::DevAi => PerformanceProfile::Gaming,
            PerformanceProfile::Gaming => PerformanceProfile::Silent,
            PerformanceProfile::Silent => PerformanceProfile::DevAi,
        };
        self.select_profile(next)
    }
}

/// Maps a confirmed [`PowerAction`] to its compositor IPC request or `systemctl` command.
pub fn action_to_command(action: PowerAction) -> PowerMenuCommand {
    match action {
        PowerAction::Lock => PowerMenuCommand::CompositorRequest(Request::CompositorCommand(
            CompositorAction::LockSession,
        )),
        PowerAction::Suspend => {
            PowerMenuCommand::RunCommand(vec!["systemctl".into(), "suspend".into()])
        }
        PowerAction::Reboot => {
            PowerMenuCommand::RunCommand(vec!["systemctl".into(), "reboot".into()])
        }
        PowerAction::Shutdown => {
            PowerMenuCommand::RunCommand(vec!["systemctl".into(), "poweroff".into()])
        }
        PowerAction::Logout => {
            let user = std::env::var("USER").unwrap_or_else(|_| "furryties".into());
            PowerMenuCommand::RunCommand(vec![
                "loginctl".into(),
                "terminate-user".into(),
                user,
            ])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_confirm_and_cancel_behave_safely() {
        let mut menu = PowerMenuOverlay::new();
        menu.open(PerformanceProfile::DevAi);

        assert!(menu.trigger_action(PowerAction::Reboot).is_none());
        assert!(menu.pending.is_some());
        assert!(menu.step(2.5).is_none());
        let progress = menu.pending.unwrap().progress();
        assert!((progress - 0.5).abs() < 0.01);

        menu.cancel();
        assert!(menu.pending.is_none());
        assert!(menu.visible);

        assert!(menu.trigger_action(PowerAction::Shutdown).is_none());
        let cmd = menu.step(5.5).unwrap();
        assert_eq!(
            cmd,
            PowerMenuCommand::RunCommand(vec!["systemctl".into(), "poweroff".into()])
        );
        assert!(!menu.visible);
    }

    #[test]
    fn lock_executes_immediately_and_profiles_cycle() {
        let mut menu = PowerMenuOverlay::new();
        menu.open(PerformanceProfile::DevAi);

        let lock_cmd = menu.trigger_action(PowerAction::Lock).unwrap();
        assert_eq!(
            lock_cmd,
            PowerMenuCommand::CompositorRequest(Request::CompositorCommand(
                CompositorAction::LockSession
            ))
        );

        let p1 = menu.cycle_profile();
        assert_eq!(
            p1,
            PowerMenuCommand::DaemonRequest(Request::SetProfile(PerformanceProfile::Gaming))
        );
        let p2 = menu.cycle_profile();
        assert_eq!(
            p2,
            PowerMenuCommand::DaemonRequest(Request::SetProfile(PerformanceProfile::Silent))
        );
    }
}
