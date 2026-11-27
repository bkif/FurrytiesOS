//! Versioned wire protocol messages for Onyx OS IPC.

use crate::types::{
    AudioState, AudioTarget, BluetoothState, HardwareMetrics, NetworkState, NotificationPayload,
    PerformanceProfile, SystemStatus, ThemeTokens, WorkspaceSnapshot,
};
use crate::PROTOCOL_VERSION;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Wire encoding format for framed IPC messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WireFormat {
    #[default]
    Json,
    Bincode,
}

/// Versioned envelope wrapping every request, response, or event on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub version: u16,
    pub correlation_id: u64,
    pub payload: MessagePayload,
}

impl Envelope {
    pub fn request(correlation_id: u64, req: Request) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            correlation_id,
            payload: MessagePayload::Request(req),
        }
    }

    pub fn response(correlation_id: u64, resp: Response) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            correlation_id,
            payload: MessagePayload::Response(resp),
        }
    }

    pub fn event(ev: Event) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            correlation_id: 0,
            payload: MessagePayload::Event(ev),
        }
    }
}

/// Top-level message discriminant inside an [`Envelope`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MessagePayload {
    Request(Request),
    Response(Response),
    Event(Event),
}

/// Compositor actions forwarded through the IPC bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompositorAction {
    SwitchWorkspace { id: u8 },
    MoveWindowToWorkspace { window_id: Option<u64>, workspace_id: u8 },
    CloseFocusedWindow,
    ToggleFullscreen,
    ToggleFloating,
    CycleLayout,
    FocusWindow { window_id: u64 },
    LockSession,
    ToggleLauncher,
    ToggleControlCenter,
    ReloadConfig,
}

/// Client-to-server RPC request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Ping,
    Subscribe,
    GetStatus,
    GetWorkspaces,
    SetProfile(PerformanceProfile),
    ApplyTheme {
        wallpaper: Option<PathBuf>,
        seed_hex: Option<String>,
        dark_mode: bool,
    },
    SetWallpaper(PathBuf),
    SetVolume {
        target: AudioTarget,
        level: f32,
        muted: bool,
    },
    SetBrightness {
        level: f32,
    },
    ConnectWifi {
        ssid: String,
        password: Option<String>,
    },
    ScanWifi,
    SetBluetoothPower {
        powered: bool,
    },
    PushNotification(NotificationPayload),
    CompositorCommand(CompositorAction),
    PublishWorkspaces(Vec<WorkspaceSnapshot>),
}

/// Server-to-client RPC response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Ok,
    Pong { uptime_secs: u64 },
    Subscribed,
    Status(Box<SystemStatus>),
    Workspaces(Vec<WorkspaceSnapshot>),
    Theme(Box<ThemeTokens>),
    Audio(AudioState),
    Network(NetworkState),
    Bluetooth(BluetoothState),
    Error(String),
}

/// Asynchronous broadcast event pushed to subscribed clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    MetricsTick(HardwareMetrics),
    ThemeUpdated(Box<ThemeTokens>),
    WorkspacesChanged(Vec<WorkspaceSnapshot>),
    NotificationAdded(NotificationPayload),
    ProfileChanged(PerformanceProfile),
    AudioChanged(AudioState),
    NetworkChanged(NetworkState),
    BluetoothChanged(BluetoothState),
    BrightnessChanged(f32),
    WallpaperChanged(PathBuf),
}
