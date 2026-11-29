//! Unified Notification Center combining the rule engine, Do Not Disturb mode,
//! animated toast stack, and persistent history drawer.

pub mod drawer;
pub mod rules;
pub mod toast_stack;

use crate::notifications::drawer::NotificationDrawer;
use crate::notifications::rules::NotificationRuleEngine;
use crate::notifications::toast_stack::ToastStack;
use furryties_ipc::types::NotificationPayload;
use uuid::Uuid;

/// Complete desktop notification manager for `furryties-shell`.
#[derive(Debug)]
pub struct NotificationCenter {
    pub dnd_enabled: bool,
    pub rules: NotificationRuleEngine,
    pub toasts: ToastStack,
    pub drawer: NotificationDrawer,
}

impl NotificationCenter {
    pub fn new() -> Self {
        Self {
            dnd_enabled: false,
            rules: NotificationRuleEngine::new(),
            toasts: ToastStack::default(),
            drawer: NotificationDrawer::default(),
        }
    }

    /// Evaluates rules, stores in drawer history, and displays a toast unless silenced/DND.
    pub fn push(&mut self, payload: NotificationPayload) {
        let eval = self.rules.evaluate(payload);
        if eval.drop {
            return;
        }
        self.drawer.record(eval.payload.clone());
        let show_toast = !eval.silent && (!self.dnd_enabled || eval.bypass_dnd);
        if show_toast {
            self.toasts.push(eval.payload);
        }
    }

    pub fn dismiss(&mut self, id: Uuid) {
        self.toasts.dismiss(id);
        self.drawer.remove(id);
    }

    pub fn toggle_dnd(&mut self) -> bool {
        self.dnd_enabled = !self.dnd_enabled;
        self.dnd_enabled
    }

    pub fn step(&mut self, dt: f32) -> Vec<Uuid> {
        self.toasts.step(dt)
    }

    pub fn unread_count(&self) -> usize {
        self.drawer.unread_count
    }
}

impl Default for NotificationCenter {
    fn default() -> Self {
        Self::new()
    }
}
