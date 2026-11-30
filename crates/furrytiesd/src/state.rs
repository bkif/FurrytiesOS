//! Shared daemon state (`Arc<RwLock<SystemState>>`) holding telemetry across
//! all sampling tiers, profiles, audio, D-Bus caches, settings, and workspaces.

use crate::audio::AudioMixer;
use crate::config::DaemonConfig;
use furryties_ipc::app_types::{
    BatteryMetrics, DiskReport, KeymapSpec, SettingsPatch, SettingsSnapshot, ThermalReport,
};
use furryties_ipc::compositor_types::DisplayOutput;
use furryties_ipc::protocol::Event;
use furryties_ipc::types::{
    AudioState, BluetoothState, HardwareMetrics, NetworkState, NotificationPayload,
    PerformanceProfile, SystemStatus, ThemeTokens, WorkspaceSnapshot,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

const MAX_NOTIFICATIONS: usize = 64;

/// Shared mutable state owned by `furrytiesd`.
pub struct SystemState {
    pub started_at: Instant,
    pub config: DaemonConfig,
    pub config_path: Option<PathBuf>,
    pub profile: PerformanceProfile,
    pub metrics: HardwareMetrics,
    pub thermals: ThermalReport,
    pub disks: DiskReport,
    pub battery: BatteryMetrics,
    pub audio: AudioState,
    pub mixer: AudioMixer,
    pub network: NetworkState,
    pub bluetooth: BluetoothState,
    pub theme: ThemeTokens,
    pub keymap: KeymapSpec,
    pub settings: SettingsSnapshot,
    pub outputs: Vec<DisplayOutput>,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub notifications: VecDeque<NotificationPayload>,
    pub brightness: f32,
}

impl SystemState {
    pub fn new() -> Self {
        Self::with_config(DaemonConfig::default())
    }

    pub fn with_config(config: DaemonConfig) -> Self {
        let workspaces = (1..=9)
            .map(|id| WorkspaceSnapshot {
                id,
                name: id.to_string(),
                active: id == 1,
                layout: "bsp".into(),
                windows: Vec::new(),
            })
            .collect();

        let theme = if furryties_theme::resolve_default_wallpaper_path().is_some() {
            furryties_theme::theme_from_default_wallpaper(config.dark_mode)
        } else {
            furryties_theme::theme_from_hex(&config.default_seed_hex, config.dark_mode)
                .unwrap_or_default()
        };
        let mut settings = SettingsSnapshot::default();
        settings.profile = config.default_profile;
        settings.dark_mode = config.dark_mode;
        settings.seed_hex = theme.seed_hex.clone();
        settings.wallpaper = theme.wallpaper.clone();
        settings.glass = theme.glass;

        Self {
            started_at: Instant::now(),
            profile: config.default_profile,
            config,
            config_path: None,
            metrics: HardwareMetrics::default(),
            thermals: ThermalReport::default(),
            disks: DiskReport {
                timestamp: chrono::Utc::now(),
                devices: Vec::new(),
                total_read_kib_s: 0.0,
                total_write_kib_s: 0.0,
            },
            battery: BatteryMetrics::default(),
            audio: AudioState::default(),
            mixer: AudioMixer::default(),
            network: NetworkState::default(),
            bluetooth: BluetoothState::default(),
            theme,
            keymap: KeymapSpec::default(),
            settings,
            outputs: vec![DisplayOutput {
                name: "DP-1".into(),
                width: 2560,
                height: 1440,
                refresh_hz: 144.0,
                scale: 1.0,
                focused: true,
            }],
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

    pub fn dismiss_notification(&mut self, id: Uuid) -> bool {
        let before = self.notifications.len();
        self.notifications.retain(|n| n.id != id);
        self.notifications.len() < before
    }

    /// Merges a [`SettingsPatch`] into the active [`SettingsSnapshot`].
    pub fn apply_settings_patch(&mut self, patch: SettingsPatch) -> SettingsSnapshot {
        let entry = self
            .settings
            .sections
            .entry(patch.section)
            .or_default();
        for (k, v) in patch.values {
            entry.insert(k, v);
        }
        self.settings.profile = self.profile;
        self.settings.keymap = self.keymap.clone();
        self.settings.glass = self.theme.glass;
        self.settings.dark_mode = self.theme.dark_mode;
        self.settings.seed_hex = self.theme.seed_hex.clone();
        self.settings.wallpaper = self.theme.wallpaper.clone();
        self.settings.updated_at = chrono::Utc::now();
        self.settings.clone()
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
        Self::with_config(events_tx, DaemonConfig::default())
    }

    pub fn with_config(events_tx: broadcast::Sender<Event>, config: DaemonConfig) -> Self {
        Self {
            inner: Arc::new(RwLock::new(SystemState::with_config(config))),
            events_tx,
        }
    }

    pub fn with_config_path(
        events_tx: broadcast::Sender<Event>,
        config: DaemonConfig,
        config_path: PathBuf,
    ) -> Self {
        let mut st = SystemState::with_config(config);
        st.config_path = Some(config_path);
        Self {
            inner: Arc::new(RwLock::new(st)),
            events_tx,
        }
    }

    pub fn broadcast(&self, event: Event) {
        let _ = self.events_tx.send(event);
    }
}
