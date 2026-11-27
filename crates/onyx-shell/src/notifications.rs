//! Toast notification stack and persistent notification history drawer.

use onyx_ipc::types::NotificationPayload;
use std::collections::VecDeque;
use uuid::Uuid;

/// Manages active toast notifications and persistent drawer history.
#[derive(Debug, Default)]
pub struct NotificationCenter {
    pub active_toasts: VecDeque<NotificationPayload>,
    pub history: VecDeque<NotificationPayload>,
    pub drawer_open: bool,
}

impl NotificationCenter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, payload: NotificationPayload) {
        if self.active_toasts.len() >= 4 {
            self.active_toasts.pop_front();
        }
        self.active_toasts.push_back(payload.clone());

        if self.history.len() >= 64 {
            self.history.pop_front();
        }
        self.history.push_back(payload);
    }

    pub fn dismiss(&mut self, id: Uuid) {
        self.active_toasts.retain(|n| n.id != id);
    }
}
