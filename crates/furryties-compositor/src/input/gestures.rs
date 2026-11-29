//! Multi-touch touchpad gesture recognizer (3-finger & 4-finger swipes,
//! pinch-to-overview, and rubber-band workspace scrub transitions).

use furryties_ipc::protocol::CompositorAction;

/// High-level semantic gesture event emitted when a touchpad gesture commits or updates.
#[derive(Debug, Clone, PartialEq)]
pub enum GestureEvent {
    /// Continuous horizontal workspace scrub progress (`-1.0..=1.0`).
    WorkspaceScrub(f32),
    /// Committed compositor action once threshold is crossed.
    Trigger(CompositorAction),
    /// Gesture cancelled (fingers lifted before threshold or hold interrupted).
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveGesture {
    None,
    Swipe { fingers: u32 },
    Pinch { fingers: u32 },
}

/// Stateful libinput multi-touch gesture recognizer.
#[derive(Debug, Clone)]
pub struct GestureRecognizer {
    active: ActiveGesture,
    accum_dx: f32,
    accum_dy: f32,
    scale: f32,
    pub swipe_threshold: f32,
    pub natural_scroll: bool,
    pub current_workspace: u8,
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl GestureRecognizer {
    pub fn new() -> Self {
        Self {
            active: ActiveGesture::None,
            accum_dx: 0.0,
            accum_dy: 0.0,
            scale: 1.0,
            swipe_threshold: 90.0,
            natural_scroll: true,
            current_workspace: 1,
        }
    }

    pub fn begin_swipe(&mut self, fingers: u32) {
        self.active = ActiveGesture::Swipe { fingers };
        self.accum_dx = 0.0;
        self.accum_dy = 0.0;
    }

    pub fn update_swipe(&mut self, dx: f32, dy: f32) -> Option<GestureEvent> {
        let ActiveGesture::Swipe { fingers } = self.active else {
            return None;
        };
        let sign = if self.natural_scroll { -1.0 } else { 1.0 };
        self.accum_dx += dx * sign;
        self.accum_dy += dy * sign;

        if fingers == 3 && self.accum_dx.abs() > self.accum_dy.abs() {
            let progress = (self.accum_dx / (self.swipe_threshold * 2.0)).clamp(-1.0, 1.0);
            return Some(GestureEvent::WorkspaceScrub(progress));
        }
        None
    }

    pub fn end_swipe(&mut self, cancelled: bool) -> GestureEvent {
        let prev = self.active;
        self.active = ActiveGesture::None;
        if cancelled {
            return GestureEvent::Cancelled;
        }
        let ActiveGesture::Swipe { fingers } = prev else {
            return GestureEvent::Cancelled;
        };

        if fingers == 3 {
            if self.accum_dx.abs() >= self.accum_dy.abs()
                && self.accum_dx.abs() >= self.swipe_threshold
            {
                let next_ws = if self.accum_dx > 0.0 {
                    (self.current_workspace + 1).min(9)
                } else {
                    self.current_workspace.saturating_sub(1).max(1)
                };
                self.current_workspace = next_ws;
                return GestureEvent::Trigger(CompositorAction::SwitchWorkspace { id: next_ws });
            } else if self.accum_dy <= -self.swipe_threshold {
                return GestureEvent::Trigger(CompositorAction::ToggleLauncher);
            } else if self.accum_dy >= self.swipe_threshold {
                return GestureEvent::Trigger(CompositorAction::ToggleControlCenter);
            }
        } else if fingers == 4 && self.accum_dy.abs() >= self.swipe_threshold {
            return GestureEvent::Trigger(CompositorAction::CycleLayout);
        }

        GestureEvent::Cancelled
    }

    pub fn begin_pinch(&mut self, fingers: u32) {
        self.active = ActiveGesture::Pinch { fingers };
        self.scale = 1.0;
    }

    pub fn update_pinch(&mut self, scale: f32) {
        if matches!(self.active, ActiveGesture::Pinch { .. }) {
            self.scale = scale.clamp(0.1, 5.0);
        }
    }

    pub fn end_pinch(&mut self, cancelled: bool) -> GestureEvent {
        let prev = self.active;
        self.active = ActiveGesture::None;
        if cancelled {
            return GestureEvent::Cancelled;
        }
        if let ActiveGesture::Pinch { fingers } = prev {
            if fingers >= 3 {
                if self.scale <= 0.72 {
                    return GestureEvent::Trigger(CompositorAction::ToggleLauncher);
                } else if self.scale >= 1.35 {
                    return GestureEvent::Trigger(CompositorAction::ToggleFullscreen);
                }
            }
        }
        GestureEvent::Cancelled
    }
}
