//! Shared daemon state (`Arc<RwLock<SystemState>>`) with IPC broadcast helpers.

use onyx_ipc::protocol::Event;
use onyx_ipc::types::{
    AudioState, BluetoothState, HardwareMetrics, NetworkState, NotificationPayload,
    PerformanceProfile, SystemStatus, ThemeTokens, WorkspaceSnapshot,
};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{broadcast, RwLock};

const MAX_NOTIFICATIONS: usize = 64;

/// Shared mutable state owned by `onyxd`.
pub struct SystemState {
    pub started_at: Instant,
    pub profile: PerformanceProfile,
    pub metrics: HardwareMetrics,
    pub audio: AudioState,
    pub network: NetworkState,
    pub bluetooth: BluetoothState,
    pub theme: ThemeTokens,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub notifications: VecDeque<NotificationPayload>,
    pub brightness: f32,
}

impl SystemState {
    pub fn new() -> Self {
        let workspaces = (1..=9)
            .map(|id| WorkspaceSnapshot {
                id,
                name: id.to_string(),
                active: id == 1,
                layout: "bsp".into(),
                windows: Vec::new(),
            })
            .collect();

        Self {
            started_at: Instant::now(),
            profile: PerformanceProfile::DevAi,
            metrics: HardwareMetrics::default(),
            audio: AudioState::default(),
            network: NetworkState::default(),
            bluetooth: BluetoothState::default(),
            theme: ThemeTokens::default(),
            workspaces,
            notifications: VecDeque::with_capacity(MAX_NOTIFICATIONS),
            brightness: 0.85,
        }
    }

    pub fn snapshot(&self) -> SystemStatus {
        SystemStatus {
            profile: self.profile,
            metrics: self.metrics.clone(),
            audio: self.audio.clone(),
            network: self.network.clone(),
            bluetooth: self.bluetooth.clone(),
            theme: self.theme.clone(),
            workspaces: self.workspaces.clone(),
            brightness: self.brightness,
        }
    }

    pub fn push_notification(&mut self, payload: NotificationPayload) {
        if self.notifications.len() >= MAX_NOTIFICATIONS {
            self.notifications.pop_front();
        }
        self.notifications.push_back(payload);
    }
}

impl Default for SystemState {
    fn default() -> Self {
        Self::new()
    }
}

/// Thread-safe handle combining `SystemState` and the IPC event broadcaster.
#[derive(Clone)]
pub struct SharedDaemonState {
    pub inner: Arc<RwLock<SystemState>>,
    pub events_tx: broadcast::Sender<Event>,
}

impl SharedDaemonState {
    pub fn new(events_tx: broadcast::Sender<Event>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(SystemState::new())),
            events_tx,
        }
    }

    pub fn broadcast(&self, event: Event) {
        let _ = self.events_tx.send(event);
    }
}
