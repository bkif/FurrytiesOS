//! Versioned wire protocol messages for FurrytiesOS IPC.
//!
//! Covers system daemon telemetry/profiles (`furrytiesd`), Wayland compositor
//! control (`furryties-compositor`), theme/Liquid Glass updates (`furryties-theme`),
//! and native FurrytiesOS apps (`furryties-code`, `furryties-pkg`, `furryties-settings`, `furryties-ai`).

use crate::app_types::{
    AiModelInfo, AiPromptRequest, AiStreamChunkPayload, BatteryMetrics, CodeDiagnosticSummary,
    CodeOpenRequest, DiskReport, GlassParamsUpdate, KeymapSpec, PackageQuery, PackageRecord,
    PackageTransactionSummary, SettingsPatch, SettingsSnapshot, ThermalReport,
};
use crate::compositor_types::DisplayOutput;
use crate::subscription::EventTopic;
use crate::types::{
    AudioState, AudioTarget, BluetoothState, HardwareMetrics, LiquidGlassUniforms, NetworkState,
    NotificationPayload, PerformanceProfile, SystemStatus, ThemeTokens, WorkspaceSnapshot,
};
use crate::PROTOCOL_VERSION;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Wire encoding format for framed IPC messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WireFormat {
    #[default]
    Json,
    Bincode,
}

/// Priority class assigned to an RPC request for scheduling and rate-limit bypass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RequestPriority {
    Background = 0,
    Normal = 1,
    Interactive = 2,
    Control = 3,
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

    pub fn is_event(&self) -> bool {
        matches!(self.payload, MessagePayload::Event(_))
    }

    pub fn is_request(&self) -> bool {
        matches!(self.payload, MessagePayload::Request(_))
    }

    pub fn is_response(&self) -> bool {
        matches!(self.payload, MessagePayload::Response(_))
    }
}

/// Top-level message discriminant inside an [`Envelope`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MessagePayload {
    Request(Request),
    Response(Response),
    Event(Event),
}

/// Directional focus/move orientation for compositor commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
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
    FocusDirection(Direction),
    SwapDirection(Direction),
    ResizeFocused { delta_x: i32, delta_y: i32 },
    ToggleScratchpad,
    ToggleOverview,
    LockSession,
    ToggleLauncher,
    ToggleControlCenter,
    ToggleAiDrawer,
    ReloadConfig,
    SetOutputScale { output: String, scale_millis: u32 },
    PauseWallpaper,
    ResumeWallpaper,
}

/// Client-to-server RPC request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Ping,
    Heartbeat {
        client_timestamp_ms: u64,
    },
    Subscribe,
    SubscribeTopics(Vec<EventTopic>),
    UnsubscribeTopics(Vec<EventTopic>),
    GetStatus,
    GetWorkspaces,
    GetOutputs,
    GetThermalZones,
    GetDiskMetrics,
    GetBatteryMetrics,
    SetProfile(PerformanceProfile),
    ApplyTheme {
        wallpaper: Option<PathBuf>,
        seed_hex: Option<String>,
        dark_mode: bool,
    },
    SetGlassParams(GlassParamsUpdate),
    SetKeymap(KeymapSpec),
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
    DisconnectWifi,
    ScanWifi,
    SetBluetoothPower {
        powered: bool,
    },
    ConnectBluetooth {
        address: String,
    },
    PushNotification(NotificationPayload),
    DismissNotification {
        id: Uuid,
    },
    CompositorCommand(CompositorAction),
    PublishWorkspaces(Vec<WorkspaceSnapshot>),
    QueryPackages(PackageQuery),
    PlanPackageTransaction {
        packages: Vec<String>,
        remove: bool,
        create_snapshot: bool,
    },
    GetSettings,
    ApplySettings(SettingsPatch),
    AiPrompt(AiPromptRequest),
    AiCancel {
        session_id: Uuid,
    },
    AiListModels,
    CodeOpenFile(CodeOpenRequest),
    PublishCodeDiagnostics(CodeDiagnosticSummary),
}

impl Request {
    /// Returns a stable canonical RPC method name used in router metrics,
    /// tracing spans, and access-control audit logs.
    pub fn method_name(&self) -> &'static str {
        match self {
            Self::Ping => "sys.ping",
            Self::Heartbeat { .. } => "sys.heartbeat",
            Self::Subscribe => "bus.subscribe",
            Self::SubscribeTopics(_) => "bus.subscribe_topics",
            Self::UnsubscribeTopics(_) => "bus.unsubscribe_topics",
            Self::GetStatus => "sys.get_status",
            Self::GetWorkspaces => "compositor.get_workspaces",
            Self::GetOutputs => "compositor.get_outputs",
            Self::GetThermalZones => "telemetry.get_thermals",
            Self::GetDiskMetrics => "telemetry.get_disks",
            Self::GetBatteryMetrics => "telemetry.get_battery",
            Self::SetProfile(_) => "profile.set",
            Self::ApplyTheme { .. } => "theme.apply",
            Self::SetGlassParams(_) => "theme.set_glass_params",
            Self::SetKeymap(_) => "input.set_keymap",
            Self::SetWallpaper(_) => "theme.set_wallpaper",
            Self::SetVolume { .. } => "audio.set_volume",
            Self::SetBrightness { .. } => "display.set_brightness",
            Self::ConnectWifi { .. } => "network.connect_wifi",
            Self::DisconnectWifi => "network.disconnect_wifi",
            Self::ScanWifi => "network.scan_wifi",
            Self::SetBluetoothPower { .. } => "bluetooth.set_power",
            Self::ConnectBluetooth { .. } => "bluetooth.connect",
            Self::PushNotification(_) => "notify.push",
            Self::DismissNotification { .. } => "notify.dismiss",
            Self::CompositorCommand(_) => "compositor.command",
            Self::PublishWorkspaces(_) => "compositor.publish_workspaces",
            Self::QueryPackages(_) => "pkg.query",
            Self::PlanPackageTransaction { .. } => "pkg.plan_transaction",
            Self::GetSettings => "settings.get",
            Self::ApplySettings(_) => "settings.apply",
            Self::AiPrompt(_) => "ai.prompt",
            Self::AiCancel { .. } => "ai.cancel",
            Self::AiListModels => "ai.list_models",
            Self::CodeOpenFile(_) => "code.open_file",
            Self::PublishCodeDiagnostics(_) => "code.publish_diagnostics",
        }
    }

    /// Returns whether this request mutates system, compositor, or user state.
    pub fn is_mutating(&self) -> bool {
        !matches!(
            self,
            Self::Ping
                | Self::Heartbeat { .. }
                | Self::Subscribe
                | Self::SubscribeTopics(_)
                | Self::UnsubscribeTopics(_)
                | Self::GetStatus
                | Self::GetWorkspaces
                | Self::GetOutputs
                | Self::GetThermalZones
                | Self::GetDiskMetrics
                | Self::GetBatteryMetrics
                | Self::QueryPackages(_)
                | Self::GetSettings
                | Self::AiListModels
        )
    }

    /// Returns whether the operation requires elevated privileges (root or active session owner).
    pub fn requires_elevated_peer(&self) -> bool {
        matches!(
            self,
            Self::SetProfile(_)
                | Self::ConnectWifi { .. }
                | Self::DisconnectWifi
                | Self::SetBluetoothPower { .. }
                | Self::ConnectBluetooth { .. }
                | Self::PlanPackageTransaction { .. }
                | Self::ApplySettings(_)
        )
    }

    /// Priority hint for rate-limiting bypass and router scheduling.
    pub fn priority(&self) -> RequestPriority {
        match self {
            Self::Ping
            | Self::Heartbeat { .. }
            | Self::Subscribe
            | Self::SubscribeTopics(_)
            | Self::UnsubscribeTopics(_) => RequestPriority::Control,
            Self::CompositorCommand(_)
            | Self::SetVolume { .. }
            | Self::SetBrightness { .. }
            | Self::SetGlassParams(_)
            | Self::AiCancel { .. } => RequestPriority::Interactive,
            Self::QueryPackages(_) | Self::ScanWifi | Self::AiPrompt(_) => {
                RequestPriority::Background
            }
            _ => RequestPriority::Normal,
        }
    }
}

/// Server-to-client RPC response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Ok,
    Pong {
        uptime_secs: u64,
    },
    HeartbeatAck {
        client_timestamp_ms: u64,
        server_timestamp_ms: u64,
    },
    Subscribed,
    SubscribedTopics(Vec<EventTopic>),
    Status(Box<SystemStatus>),
    Workspaces(Vec<WorkspaceSnapshot>),
    Outputs(Vec<DisplayOutput>),
    ThermalZones(ThermalReport),
    DiskMetrics(DiskReport),
    BatteryMetrics(BatteryMetrics),
    Theme(Box<ThemeTokens>),
    GlassParams(LiquidGlassUniforms),
    Keymap(KeymapSpec),
    Audio(AudioState),
    Network(NetworkState),
    Bluetooth(BluetoothState),
    Packages(Vec<PackageRecord>),
    PackageTransaction(PackageTransactionSummary),
    Settings(Box<SettingsSnapshot>),
    AiAccepted {
        session_id: Uuid,
    },
    AiModels(Vec<AiModelInfo>),
    Error(String),
}

impl Response {
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

/// Asynchronous broadcast event pushed to subscribed clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    MetricsTick(HardwareMetrics),
    ThermalUpdated(ThermalReport),
    DiskUpdated(DiskReport),
    BatteryUpdated(BatteryMetrics),
    ThemeUpdated(Box<ThemeTokens>),
    GlassParamsUpdated(LiquidGlassUniforms),
    KeymapChanged(KeymapSpec),
    WorkspacesChanged(Vec<WorkspaceSnapshot>),
    OutputsChanged(Vec<DisplayOutput>),
    NotificationAdded(NotificationPayload),
    NotificationDismissed(Uuid),
    ProfileChanged(PerformanceProfile),
    AudioChanged(AudioState),
    NetworkChanged(NetworkState),
    BluetoothChanged(BluetoothState),
    BrightnessChanged(f32),
    WallpaperChanged(PathBuf),
    SettingsChanged(Box<SettingsSnapshot>),
    PackagesChanged(PackageTransactionSummary),
    AiStreamChunk(AiStreamChunkPayload),
    CodeDiagnosticsUpdated(CodeDiagnosticSummary),
}

impl Event {
    /// Returns the [`EventTopic`] associated with this event.
    pub fn topic(&self) -> EventTopic {
        EventTopic::of(self)
    }

    /// Returns whether newer events of this variant safely supersede queued
    /// older events when a client experiences backpressure.
    pub fn is_coalescable(&self) -> bool {
        matches!(
            self,
            Self::MetricsTick(_)
                | Self::ThermalUpdated(_)
                | Self::DiskUpdated(_)
                | Self::BatteryUpdated(_)
                | Self::BrightnessChanged(_)
                | Self::GlassParamsUpdated(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_metadata_classification() {
        assert_eq!(Request::Ping.method_name(), "sys.ping");
        assert!(!Request::Ping.is_mutating());
        assert_eq!(Request::Ping.priority(), RequestPriority::Control);

        let prof = Request::SetProfile(PerformanceProfile::Gaming);
        assert!(prof.is_mutating());
        assert!(prof.requires_elevated_peer());

        let ai = Request::AiPrompt(AiPromptRequest::simple("llama3.2", "status?"));
        assert_eq!(ai.method_name(), "ai.prompt");
        assert_eq!(ai.priority(), RequestPriority::Background);
    }

    #[test]
    fn event_coalescing_policy() {
        assert!(Event::MetricsTick(HardwareMetrics::default()).is_coalescable());
        assert!(Event::BrightnessChanged(0.75).is_coalescable());
        assert!(!Event::ProfileChanged(PerformanceProfile::DevAi).is_coalescable());
    }
}
