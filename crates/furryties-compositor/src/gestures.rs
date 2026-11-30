//! Multi-touch 3- and 4-finger touchpad swipe and pinch gesture recognizer for
//! `furryties-compositor`.
//!
//! Converts raw `libinput` gesture begin/update/end events into smooth spring-driven
//! workspace transitions, Exposé Window Overview toggles, App Launcher / Control Center
//! reveals, and window fullscreen pinch actions with deadzone hysteresis and velocity
//! projection.

use furryties_ipc::protocol::CompositorAction;
use serde::{Deserialize, Serialize};

/// Cardinal axis resolved once a swipe gesture leaves the deadzone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwipeAxis {
    Horizontal,
    Vertical,
}

/// Direction of a completed or active multi-finger swipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwipeDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Active multi-touch gesture kind currently being tracked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GestureKind {
    Swipe { fingers: u32 },
    Pinch { fingers: u32 },
}

/// Configurable thresholds and bindings for touchpad gestures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TouchpadGestureConfig {
    /// Minimum cumulative delta (in libinput normalized mm units) before axis lock.
    pub deadzone_px: f32,
    /// Distance required to reach 100% progress (`1.0`).
    pub full_swipe_distance_px: f32,
    /// Progress threshold above which releasing commits the gesture even at low speed.
    pub commit_progress_threshold: f32,
    /// Instantaneous velocity threshold (`px/sec`) that commits a quick flick.
    pub flick_velocity_px_s: f32,
    /// Scale ratio delta required for a 3/4-finger pinch-in or pinch-out commit.
    pub pinch_commit_delta: f32,
    /// Invert horizontal swipe direction ("natural scrolling" style).
    pub natural_swipe: bool,
}

impl Default for TouchpadGestureConfig {
    fn default() -> Self {
        Self {
            deadzone_px: 14.0,
            full_swipe_distance_px: 180.0,
            commit_progress_threshold: 0.38,
            flick_velocity_px_s: 360.0,
            pinch_commit_delta: 0.22,
            natural_swipe: true,
        }
    }
}

/// Live visual feedback frame emitted while the user's fingers are still on the touchpad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GesturePreviewFrame {
    pub kind: GestureKind,
    pub locked_axis: Option<SwipeAxis>,
    pub direction: Option<SwipeDirection>,
    /// Signed normalized progress in `-1.0..=1.0` (or pinch scale delta).
    pub progress: f32,
    pub scale: f32,
    pub rotation_deg: f32,
}

/// High-level semantic action emitted when a gesture commits on release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GestureOutcome {
    WorkspaceNext,
    WorkspacePrev,
    ToggleOverview,
    ToggleLauncher,
    ToggleControlCenter,
    ToggleFullscreen,
    Cancel,
}

impl GestureOutcome {
    /// Converts a semantic gesture outcome into a compositor IPC action given the active workspace.
    pub fn to_compositor_action(self, active_workspace: u8, max_workspaces: u8) -> Option<CompositorAction> {
        let cap = max_workspaces.clamp(1, 9);
        match self {
            Self::WorkspaceNext => {
                let next = if active_workspace >= cap { 1 } else { active_workspace + 1 };
                Some(CompositorAction::SwitchWorkspace { id: next })
            }
            Self::WorkspacePrev => {
                let prev = if active_workspace <= 1 { cap } else { active_workspace - 1 };
                Some(CompositorAction::SwitchWorkspace { id: prev })
            }
            Self::ToggleOverview => Some(CompositorAction::ToggleOverview),
            Self::ToggleLauncher => Some(CompositorAction::ToggleLauncher),
            Self::ToggleControlCenter => Some(CompositorAction::ToggleControlCenter),
            Self::ToggleFullscreen => Some(CompositorAction::ToggleFullscreen),
            Self::Cancel => None,
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveGestureState {
    kind: GestureKind,
    total_dx: f32,
    total_dy: f32,
    last_vx: f32,
    last_vy: f32,
    scale: f32,
    rotation_deg: f32,
    locked_axis: Option<SwipeAxis>,
    last_timestamp_ms: u64,
}

/// Stateful 3/4-finger touchpad gesture recognizer integrated into `furryties-compositor`.
#[derive(Debug, Clone)]
pub struct TouchpadGestureEngine {
    pub config: TouchpadGestureConfig,
    active: Option<ActiveGestureState>,
    pub committed_count: u64,
    pub cancelled_count: u64,
}

impl Default for TouchpadGestureEngine {
    fn default() -> Self {
        Self::new(TouchpadGestureConfig::default())
    }
}

impl TouchpadGestureEngine {
    pub fn new(config: TouchpadGestureConfig) -> Self {
        Self {
            config,
            active: None,
            committed_count: 0,
            cancelled_count: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Starts tracking a new `libinput` multi-finger swipe gesture (`3` or `4` fingers).
    pub fn begin_swipe(&mut self, fingers: u32, timestamp_ms: u64) -> bool {
        if !(3..=4).contains(&fingers) {
            return false;
        }
        self.active = Some(ActiveGestureState {
            kind: GestureKind::Swipe { fingers },
            total_dx: 0.0,
            total_dy: 0.0,
            last_vx: 0.0,
            last_vy: 0.0,
            scale: 1.0,
            rotation_deg: 0.0,
            locked_axis: None,
            last_timestamp_ms: timestamp_ms,
        });
        true
    }

    /// Starts tracking a new `libinput` multi-finger pinch gesture (`3` or `4` fingers).
    pub fn begin_pinch(&mut self, fingers: u32, timestamp_ms: u64) -> bool {
        if !(3..=4).contains(&fingers) {
            return false;
        }
        self.active = Some(ActiveGestureState {
            kind: GestureKind::Pinch { fingers },
            total_dx: 0.0,
            total_dy: 0.0,
            last_vx: 0.0,
            last_vy: 0.0,
            scale: 1.0,
            rotation_deg: 0.0,
            locked_axis: None,
            last_timestamp_ms: timestamp_ms,
        });
        true
    }

    /// Updates an active swipe with incremental `(dx, dy)` deltas and returns live preview telemetry.
    pub fn update_swipe(&mut self, dx: f32, dy: f32, timestamp_ms: u64) -> Option<GesturePreviewFrame> {
        let st = self.active.as_mut()?;
        if !matches!(st.kind, GestureKind::Swipe { .. }) {
            return None;
        }
        let dt_secs = ((timestamp_ms.saturating_sub(st.last_timestamp_ms)).max(1) as f32) / 1000.0;
        st.last_timestamp_ms = timestamp_ms;
        st.total_dx += dx;
        st.total_dy += dy;
        st.last_vx = dx / dt_secs;
        st.last_vy = dy / dt_secs;

        if st.locked_axis.is_none() {
            let mag = (st.total_dx * st.total_dx + st.total_dy * st.total_dy).sqrt();
            if mag >= self.config.deadzone_px {
                st.locked_axis = Some(if st.total_dx.abs() >= st.total_dy.abs() {
                    SwipeAxis::Horizontal
                } else {
                    SwipeAxis::Vertical
                });
            }
        }

        let denom = self.config.full_swipe_distance_px.max(10.0);
        let (direction, progress) = match st.locked_axis {
            Some(SwipeAxis::Horizontal) => {
                let dir = if st.total_dx >= 0.0 {
                    SwipeDirection::Right
                } else {
                    SwipeDirection::Left
                };
                (Some(dir), (st.total_dx / denom).clamp(-1.0, 1.0))
            }
            Some(SwipeAxis::Vertical) => {
                let dir = if st.total_dy >= 0.0 {
                    SwipeDirection::Down
                } else {
                    SwipeDirection::Up
                };
                (Some(dir), (st.total_dy / denom).clamp(-1.0, 1.0))
            }
            None => (None, 0.0),
        };

        Some(GesturePreviewFrame {
            kind: st.kind,
            locked_axis: st.locked_axis,
            direction,
            progress,
            scale: st.scale,
            rotation_deg: st.rotation_deg,
        })
    }

    /// Updates an active pinch gesture with `scale` (1.0 = neutral) and `rotation_delta_deg`.
    pub fn update_pinch(
        &mut self,
        scale: f32,
        rotation_delta_deg: f32,
        timestamp_ms: u64,
    ) -> Option<GesturePreviewFrame> {
        let st = self.active.as_mut()?;
        if !matches!(st.kind, GestureKind::Pinch { .. }) {
            return None;
        }
        st.last_timestamp_ms = timestamp_ms;
        st.scale = scale.clamp(0.15, 4.0);
        st.rotation_deg += rotation_delta_deg;

        Some(GesturePreviewFrame {
            kind: st.kind,
            locked_axis: None,
            direction: None,
            progress: (st.scale - 1.0).clamp(-1.0, 1.0),
            scale: st.scale,
            rotation_deg: st.rotation_deg,
        })
    }

    /// Finishes the current gesture and resolves the committed [`GestureOutcome`].
    pub fn end_gesture(&mut self, cancelled: bool) -> GestureOutcome {
        let Some(st) = self.active.take() else {
            return GestureOutcome::Cancel;
        };
        if cancelled {
            self.cancelled_count += 1;
            return GestureOutcome::Cancel;
        }

        let outcome = match st.kind {
            GestureKind::Swipe { fingers } => self.resolve_swipe_outcome(&st, fingers),
            GestureKind::Pinch { fingers } => self.resolve_pinch_outcome(&st, fingers),
        };

        if outcome == GestureOutcome::Cancel {
            self.cancelled_count += 1;
        } else {
            self.committed_count += 1;
        }
        outcome
    }

    fn resolve_swipe_outcome(&self, st: &ActiveGestureState, fingers: u32) -> GestureOutcome {
        let Some(axis) = st.locked_axis else {
            return GestureOutcome::Cancel;
        };
        let denom = self.config.full_swipe_distance_px.max(10.0);
        match axis {
            SwipeAxis::Horizontal => {
                let progress = (st.total_dx / denom).abs();
                let fast = st.last_vx.abs() >= self.config.flick_velocity_px_s;
                if progress < self.config.commit_progress_threshold && !fast {
                    return GestureOutcome::Cancel;
                }
                let raw_right = st.total_dx > 0.0;
                let go_next = if self.config.natural_swipe {
                    !raw_right
                } else {
                    raw_right
                };
                if go_next {
                    GestureOutcome::WorkspaceNext
                } else {
                    GestureOutcome::WorkspacePrev
                }
            }
            SwipeAxis::Vertical => {
                let progress = (st.total_dy / denom).abs();
                let fast = st.last_vy.abs() >= self.config.flick_velocity_px_s;
                if progress < self.config.commit_progress_threshold && !fast {
                    return GestureOutcome::Cancel;
                }
                let swiped_up = st.total_dy < 0.0;
                match (fingers, swiped_up) {
                    (3, true) => GestureOutcome::ToggleOverview,
                    (3, false) => GestureOutcome::ToggleLauncher,
                    (4, true) => GestureOutcome::ToggleOverview,
                    (4, false) => GestureOutcome::ToggleControlCenter,
                    _ => GestureOutcome::Cancel,
                }
            }
        }
    }

    fn resolve_pinch_outcome(&self, st: &ActiveGestureState, fingers: u32) -> GestureOutcome {
        let delta = st.scale - 1.0;
        if delta.abs() < self.config.pinch_commit_delta {
            return GestureOutcome::Cancel;
        }
        match (fingers, delta < 0.0) {
            (4, true) => GestureOutcome::ToggleOverview,
            (4, false) => GestureOutcome::ToggleLauncher,
            (3, _) => GestureOutcome::ToggleFullscreen,
            _ => GestureOutcome::Cancel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_finger_horizontal_swipe_switches_workspaces() {
        let mut engine = TouchpadGestureEngine::default();
        assert!(engine.begin_swipe(3, 100));
        let p1 = engine.update_swipe(-30.0, 4.0, 120).unwrap();
        assert_eq!(p1.locked_axis, Some(SwipeAxis::Horizontal));
        let p2 = engine.update_swipe(-60.0, 2.0, 150).unwrap();
        assert!(p2.progress < -0.4);

        let outcome = engine.end_gesture(false);
        assert_eq!(outcome, GestureOutcome::WorkspaceNext);
        assert_eq!(
            outcome.to_compositor_action(2, 9),
            Some(CompositorAction::SwitchWorkspace { id: 3 })
        );
        assert_eq!(engine.committed_count, 1);
    }

    #[test]
    fn four_finger_pinch_and_vertical_swipe_toggle_overview_and_control_center() {
        let mut engine = TouchpadGestureEngine::default();
        assert!(engine.begin_pinch(4, 200));
        let frame = engine.update_pinch(0.68, 3.0, 260).unwrap();
        assert!(frame.progress < -0.25);
        assert_eq!(engine.end_gesture(false), GestureOutcome::ToggleOverview);

        assert!(engine.begin_swipe(4, 400));
        let _ = engine.update_swipe(2.0, 95.0, 440);
        assert_eq!(engine.end_gesture(false), GestureOutcome::ToggleControlCenter);
    }
}
