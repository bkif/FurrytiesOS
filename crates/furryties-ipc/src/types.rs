//! Shared data models transmitted over the FurrytiesOS IPC bus.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

/// System performance profile managed by `furrytiesd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PerformanceProfile {
    Gaming,
    #[default]
    DevAi,
    Silent,
}

impl std::fmt::Display for PerformanceProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gaming => write!(f, "gaming"),
            Self::DevAi => write!(f, "dev-ai"),
            Self::Silent => write!(f, "silent"),
        }
    }
}

impl std::str::FromStr for PerformanceProfile {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gaming" | "game" => Ok(Self::Gaming),
            "dev-ai" | "devai" | "dev_ai" | "dev" => Ok(Self::DevAi),
            "silent" | "quiet" | "powersave" => Ok(Self::Silent),
            other => Err(format!("unknown performance profile '{other}'")),
        }
    }
}

/// Per-core CPU telemetry sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CpuCoreMetrics {
    pub core_id: usize,
    pub usage_percent: f32,
    pub freq_mhz: u32,
}

/// Aggregate CPU telemetry sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CpuMetrics {
    pub total_usage_percent: f32,
    pub avg_freq_mhz: u32,
    pub governor: String,
    pub cores: Vec<CpuCoreMetrics>,
    pub load_avg_1m: f32,
    pub load_avg_5m: f32,
    pub load_avg_15m: f32,
}

/// Memory and disk I/O telemetry sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MemoryMetrics {
    pub total_kib: u64,
    pub available_kib: u64,
    pub used_kib: u64,
    pub swap_total_kib: u64,
    pub swap_used_kib: u64,
    pub disk_read_kib_s: f64,
    pub disk_write_kib_s: f64,
}

impl MemoryMetrics {
    /// Returns RAM usage as a percentage in `0.0..=100.0`.
    pub fn usage_percent(&self) -> f32 {
        if self.total_kib == 0 {
            return 0.0;
        }
        (self.used_kib as f64 / self.total_kib as f64 * 100.0) as f32
    }
}

/// GPU telemetry sample (NVIDIA NVML/`nvidia-smi` or DRM sysfs fallback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GpuMetrics {
    pub name: String,
    pub driver: String,
    pub utilization_percent: f32,
    pub vram_used_mib: u64,
    pub vram_total_mib: u64,
    pub core_clock_mhz: u32,
    pub mem_clock_mhz: u32,
    pub temperature_c: f32,
    pub power_draw_watts: f32,
    pub power_limit_watts: f32,
}

/// Combined hardware telemetry snapshot broadcast on every daemon tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardwareMetrics {
    pub timestamp: DateTime<Utc>,
    pub cpu: CpuMetrics,
    pub memory: MemoryMetrics,
    pub gpu: GpuMetrics,
    pub uptime_secs: u64,
}

impl Default for HardwareMetrics {
    fn default() -> Self {
        Self {
            timestamp: Utc::now(),
            cpu: CpuMetrics::default(),
            memory: MemoryMetrics::default(),
            gpu: GpuMetrics::default(),
            uptime_secs: 0,
        }
    }
}

/// Audio target for volume/mute operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioTarget {
    DefaultSink,
    DefaultSource,
}

/// Current PipeWire audio state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AudioState {
    pub sink_name: String,
    pub sink_volume: f32,
    pub sink_muted: bool,
    pub source_name: String,
    pub source_volume: f32,
    pub source_muted: bool,
}

/// Wi-Fi access point entry discovered via NetworkManager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_strength: u8,
    pub secured: bool,
    pub active: bool,
}

/// Current networking state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NetworkState {
    pub connected: bool,
    pub active_ssid: Option<String>,
    pub ip_address: Option<String>,
    pub interface: Option<String>,
    pub rx_bytes_s: u64,
    pub tx_bytes_s: u64,
    pub available_wifi: Vec<WifiNetwork>,
}

/// Bluetooth device summary from BlueZ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDevice {
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    pub battery_percent: Option<u8>,
}

/// Current Bluetooth adapter state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BluetoothState {
    pub powered: bool,
    pub discovering: bool,
    pub devices: Vec<BluetoothDevice>,
}

/// Liquid Glass shader uniforms derived from the active Matugen HCT theme.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LiquidGlassUniforms {
    pub tint_rgba: [f32; 4],
    pub specular_rim_rgba: [f32; 4],
    pub shadow_rgba: [f32; 4],
    pub blur_radius: f32,
    pub refraction_ior: f32,
    pub chromatic_offset: f32,
    pub corner_radius: f32,
}

impl Default for LiquidGlassUniforms {
    fn default() -> Self {
        Self {
            tint_rgba: [0.07, 0.08, 0.11, 0.66],
            specular_rim_rgba: [1.0, 1.0, 1.0, 0.22],
            shadow_rgba: [0.0, 0.0, 0.0, 0.45],
            blur_radius: 18.0,
            refraction_ior: 1.48,
            chromatic_offset: 0.0025,
            corner_radius: 14.0,
        }
    }
}

/// Complete theme token bundle broadcast over IPC when the wallpaper or seed changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeTokens {
    pub seed_hex: String,
    pub dark_mode: bool,
    pub wallpaper: Option<PathBuf>,
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,
    pub secondary: String,
    pub on_secondary: String,
    pub tertiary: String,
    pub surface: String,
    pub surface_container: String,
    pub on_surface: String,
    pub on_surface_variant: String,
    pub outline: String,
    pub error: String,
    pub glass: LiquidGlassUniforms,
    pub ansi_16: [String; 16],
    pub extra: BTreeMap<String, String>,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self {
            seed_hex: "#6750A4".to_string(),
            dark_mode: true,
            wallpaper: None,
            primary: "#D0BCFF".to_string(),
            on_primary: "#381E72".to_string(),
            primary_container: "#4F378B".to_string(),
            on_primary_container: "#EADDFF".to_string(),
            secondary: "#CCC2DC".to_string(),
            on_secondary: "#332D41".to_string(),
            tertiary: "#EFB8C8".to_string(),
            surface: "#101116".to_string(),
            surface_container: "#1A1C24".to_string(),
            on_surface: "#E6E1E5".to_string(),
            on_surface_variant: "#CAC4D0".to_string(),
            outline: "#938F99".to_string(),
            error: "#F2B8B5".to_string(),
            glass: LiquidGlassUniforms::default(),
            ansi_16: [
                "#101116".into(),
                "#F28B82".into(),
                "#81C995".into(),
                "#FDD663".into(),
                "#8AB4F8".into(),
                "#D0BCFF".into(),
                "#78D9EC".into(),
                "#E6E1E5".into(),
                "#5F6368".into(),
                "#F6AEA9".into(),
                "#A8DAB5".into(),
                "#FDE293".into(),
                "#AECBFA".into(),
                "#EADDFF".into(),
                "#A1E4F2".into(),
                "#FFFFFF".into(),
            ],
            extra: BTreeMap::new(),
        }
    }
}

/// Information about a single Wayland/XWayland window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub workspace_id: u8,
    pub focused: bool,
    pub floating: bool,
    pub fullscreen: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Snapshot of a compositor workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub id: u8,
    pub name: String,
    pub active: bool,
    pub layout: String,
    pub windows: Vec<WindowInfo>,
}

/// Notification urgency level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NotificationUrgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Desktop notification payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationPayload {
    pub id: Uuid,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub urgency: NotificationUrgency,
    pub timeout_ms: u32,
    pub created_at: DateTime<Utc>,
}

impl NotificationPayload {
    /// Creates a new notification with a generated UUID and current UTC timestamp.
    pub fn new(app_name: impl Into<String>, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            app_name: app_name.into(),
            title: title.into(),
            body: body.into(),
            urgency: NotificationUrgency::Normal,
            timeout_ms: 5000,
            created_at: Utc::now(),
        }
    }
}

/// Full system status snapshot returned by `Request::GetStatus`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SystemStatus {
    pub profile: PerformanceProfile,
    pub metrics: HardwareMetrics,
    pub audio: AudioState,
    pub network: NetworkState,
    pub bluetooth: BluetoothState,
    pub theme: ThemeTokens,
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub brightness: f32,
}
