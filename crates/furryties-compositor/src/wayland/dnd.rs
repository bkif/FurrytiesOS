//! Wayland `wl_data_device` Drag-and-Drop (DnD) session state machine with
//! MIME negotiation, action arbitration (`Copy` / `Move` / `Ask`), and drag-icon
//! surface positioning.

use furryties_ui::math::Vec2;

/// Wayland `wl_data_device_manager::dnd_action` bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DndActions(pub u32);

impl DndActions {
    pub const NONE: Self = Self(0);
    pub const COPY: Self = Self(1 << 0);
    pub const MOVE: Self = Self(1 << 1);
    pub const ASK: Self = Self(1 << 2);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0 && flag.0 != 0
    }
}

/// Active drag-and-drop operation tracked by the compositor seat.
#[derive(Debug, Clone)]
pub struct DndSession {
    pub serial: u32,
    pub source_window_id: u64,
    pub target_window_id: Option<u64>,
    pub offered_mimes: Vec<String>,
    pub accepted_mime: Option<String>,
    pub source_actions: DndActions,
    pub target_actions: DndActions,
    pub target_preferred: DndActions,
    pub negotiated_action: DndActions,
    pub pointer_pos: Vec2,
    pub icon_hotspot: Vec2,
    pub dropped: bool,
}

impl DndSession {
    pub fn start(
        serial: u32,
        source_window_id: u64,
        offered_mimes: Vec<String>,
        source_actions: DndActions,
        start_pos: Vec2,
    ) -> Self {
        Self {
            serial,
            source_window_id,
            target_window_id: None,
            offered_mimes,
            accepted_mime: None,
            source_actions,
            target_actions: DndActions::NONE,
            target_preferred: DndActions::NONE,
            negotiated_action: DndActions::NONE,
            pointer_pos: start_pos,
            icon_hotspot: Vec2::ZERO,
            dropped: false,
        }
    }

    /// Updates pointer hover target and recomputes negotiated action.
    pub fn update_motion(&mut self, pos: Vec2, target_window: Option<u64>) {
        self.pointer_pos = pos;
        if self.target_window_id != target_window {
            self.target_window_id = target_window;
            self.accepted_mime = None;
            self.target_actions = DndActions::NONE;
            self.target_preferred = DndActions::NONE;
            self.negotiated_action = DndActions::NONE;
        }
    }

    /// Invoked when the hovered target client calls `wl_data_offer::accept` & `set_actions`.
    pub fn target_respond(
        &mut self,
        mime: Option<&str>,
        target_actions: DndActions,
        preferred: DndActions,
    ) {
        self.accepted_mime = mime
            .filter(|m| self.offered_mimes.iter().any(|o| o == m))
            .map(ToString::to_string);
        self.target_actions = target_actions;
        self.target_preferred = preferred;
        self.recompute_action();
    }

    fn recompute_action(&mut self) {
        if self.accepted_mime.is_none() {
            self.negotiated_action = DndActions::NONE;
            return;
        }
        let common = self.source_actions.intersect(self.target_actions);
        if common.contains(self.target_preferred) {
            self.negotiated_action = self.target_preferred;
        } else if common.contains(DndActions::MOVE) {
            self.negotiated_action = DndActions::MOVE;
        } else if common.contains(DndActions::COPY) {
            self.negotiated_action = DndActions::COPY;
        } else if common.contains(DndActions::ASK) {
            self.negotiated_action = DndActions::ASK;
        } else {
            self.negotiated_action = DndActions::NONE;
        }
    }

    /// Completes the drag gesture, returning `true` if a valid drop occurred.
    pub fn drop_now(&mut self) -> bool {
        self.dropped = true;
        self.target_window_id.is_some()
            && self.accepted_mime.is_some()
            && self.negotiated_action != DndActions::NONE
    }

    /// Screen position of the floating drag icon surface.
    pub fn icon_position(&self) -> Vec2 {
        self.pointer_pos - self.icon_hotspot
    }
}
