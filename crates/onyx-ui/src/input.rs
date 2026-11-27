//! Hit-testing, hover/active/focus-visible state machine, and keyboard navigation.

use crate::layout::LayoutResult;
use crate::math::Vec2;
use crate::widget::{InteractiveState, Widget};

/// High-level UI input event.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    PointerMove(Vec2),
    PointerDown(Vec2),
    PointerUp(Vec2),
    KeyTab { reverse: bool },
    KeyActivate,
    KeyEscape,
    TextChar(char),
    KeyBackspace,
}

/// Action emitted by the input router when a widget is interacted with.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    Clicked(u64),
    FocusChanged(Option<u64>),
    Dismissed,
}

/// Manages pointer hit-testing and keyboard focus traversal across a widget tree.
#[derive(Debug, Default)]
pub struct InputState {
    pub hovered: Option<u64>,
    pub active: Option<u64>,
    pub focused: Option<u64>,
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds the deepest node in `layout` containing `point`.
    pub fn hit_test(layout: &LayoutResult, point: Vec2) -> Option<u64> {
        if !layout.rect.contains(point) {
            return None;
        }
        for child in layout.children.iter().rev() {
            if let Some(hit) = Self::hit_test(child, point) {
                return Some(hit);
            }
        }
        Some(layout.id)
    }

    /// Processes an [`InputEvent`] against `root` and its computed `layout`,
    /// updating widget [`InteractiveState`]s and returning any triggered [`UiAction`].
    pub fn dispatch(
        &mut self,
        event: InputEvent,
        root: &mut Widget,
        layout: &LayoutResult,
    ) -> Option<UiAction> {
        let mut action = None;
        match event {
            InputEvent::PointerMove(pos) => {
                self.hovered = Self::hit_test(layout, pos);
            }
            InputEvent::PointerDown(pos) => {
                let hit = Self::hit_test(layout, pos);
                self.active = hit;
                if hit != self.focused {
                    self.focused = hit;
                    action = Some(UiAction::FocusChanged(hit));
                }
            }
            InputEvent::PointerUp(pos) => {
                let hit = Self::hit_test(layout, pos);
                if hit.is_some() && hit == self.active {
                    action = Some(UiAction::Clicked(hit.unwrap()));
                }
                self.active = None;
            }
            InputEvent::KeyTab { reverse } => {
                let mut focusables = Vec::new();
                collect_focusables(root, &mut focusables);
                if !focusables.is_empty() {
                    let next = match self.focused.and_then(|id| focusables.iter().position(|&f| f == id)) {
                        Some(idx) => {
                            if reverse {
                                (idx + focusables.len() - 1) % focusables.len()
                            } else {
                                (idx + 1) % focusables.len()
                            }
                        }
                        None => 0,
                    };
                    self.focused = Some(focusables[next]);
                    action = Some(UiAction::FocusChanged(self.focused));
                }
            }
            InputEvent::KeyActivate => {
                if let Some(id) = self.focused {
                    action = Some(UiAction::Clicked(id));
                }
            }
            InputEvent::KeyEscape => {
                self.focused = None;
                action = Some(UiAction::Dismissed);
            }
            InputEvent::TextChar(_) | InputEvent::KeyBackspace => {}
        }

        self.apply_states(root);
        action
    }

    fn apply_states(&self, node: &mut Widget) {
        if node.state != InteractiveState::Disabled {
            node.state = if self.active == Some(node.id) {
                InteractiveState::Active
            } else if self.focused == Some(node.id) && node.focusable {
                InteractiveState::FocusVisible
            } else if self.hovered == Some(node.id) {
                InteractiveState::Hover
            } else {
                InteractiveState::Default
            };
        }
        for child in &mut node.children {
            self.apply_states(child);
        }
    }
}

fn collect_focusables(node: &Widget, out: &mut Vec<u64>) {
    if node.focusable && node.state != InteractiveState::Disabled {
        out.push(node.id);
    }
    for child in &node.children {
        collect_focusables(child, out);
    }
}
