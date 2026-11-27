//! Z-index aware SDF hit-testing, pointer drag capture, focus-trap ring traversal,
//! and keyboard shortcut registry.

use crate::geometry::RoundedRect;
use crate::math::Vec2;
use std::collections::HashMap;

/// A hit-testable surface registered for a frame with Z-index ordering.
#[derive(Debug, Clone, Copy)]
pub struct HitTarget {
    pub id: u64,
    pub z_index: i32,
    pub shape: RoundedRect,
    pub blocks_pointer: bool,
}

/// Z-index sorted hit-test layer using exact [`RoundedRect`] SDF containment.
#[derive(Debug, Default)]
pub struct HitTestScene {
    targets: Vec<HitTarget>,
}

impl HitTestScene {
    pub fn new() -> Self {
        Self { targets: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.targets.clear();
    }

    pub fn push(&mut self, target: HitTarget) {
        self.targets.push(target);
    }

    /// Returns the topmost target whose rounded-rect SDF contains `point`.
    pub fn hit_test(&self, point: Vec2) -> Option<u64> {
        let mut best: Option<&HitTarget> = None;
        for t in &self.targets {
            if t.shape.contains(point) {
                match best {
                    None => best = Some(t),
                    Some(prev) if t.z_index >= prev.z_index => best = Some(t),
                    _ => {}
                }
            }
        }
        best.map(|t| t.id)
    }
}

/// Tracks pointer capture and drag delta during slider/scrollbar interactions.
#[derive(Debug, Default, Clone, Copy)]
pub struct PointerCapture {
    pub captured_id: Option<u64>,
    pub drag_origin: Vec2,
    pub last_pos: Vec2,
}

impl PointerCapture {
    pub fn begin(&mut self, id: u64, pos: Vec2) {
        self.captured_id = Some(id);
        self.drag_origin = pos;
        self.last_pos = pos;
    }

    pub fn update(&mut self, pos: Vec2) -> Vec2 {
        let delta = pos - self.last_pos;
        self.last_pos = pos;
        delta
    }

    pub fn end(&mut self) -> Option<u64> {
        self.captured_id.take()
    }
}

/// Manages `Tab` / `Shift+Tab` focus traversal with optional modal focus trapping.
#[derive(Debug, Default)]
pub struct FocusRing {
    order: Vec<u64>,
    focused: Option<u64>,
    trap_scope: Option<Vec<u64>>,
}

impl FocusRing {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_order(&mut self, ids: Vec<u64>) {
        self.order = ids;
    }

    pub fn set_focus_trap(&mut self, modal_ids: Option<Vec<u64>>) {
        self.trap_scope = modal_ids;
        if let Some(ref scope) = self.trap_scope {
            if !self.focused.map(|f| scope.contains(&f)).unwrap_or(false) {
                self.focused = scope.first().copied();
            }
        }
    }

    pub fn focused(&self) -> Option<u64> {
        self.focused
    }

    pub fn step(&mut self, reverse: bool) -> Option<u64> {
        let list = self.trap_scope.as_ref().unwrap_or(&self.order);
        if list.is_empty() {
            self.focused = None;
            return None;
        }
        let next_idx = match self.focused.and_then(|f| list.iter().position(|&id| id == f)) {
            Some(i) => {
                if reverse {
                    (i + list.len() - 1) % list.len()
                } else {
                    (i + 1) % list.len()
                }
            }
            None => 0,
        };
        self.focused = Some(list[next_idx]);
        self.focused
    }
}

/// Modifier + key combination for UI keyboard shortcuts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

/// Maps [`KeyChord`]s to semantic action identifiers.
#[derive(Debug, Default)]
pub struct ShortcutRegistry {
    bindings: HashMap<KeyChord, String>,
}

impl ShortcutRegistry {
    pub fn bind(&mut self, chord: KeyChord, action: impl Into<String>) {
        self.bindings.insert(chord, action.into());
    }

    pub fn resolve(&self, chord: &KeyChord) -> Option<&str> {
        self.bindings.get(chord).map(String::as_str)
    }
}
