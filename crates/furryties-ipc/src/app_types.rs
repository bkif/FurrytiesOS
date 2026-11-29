//! Strongly-typed domain payloads for native FurrytiesOS applications and
//! extended hardware/compositor RPCs (`furryties-code`, `furryties-pkg`, `furryties-settings`,
//! `furryties-ai`, thermal/disk/battery telemetry, keymap, and Liquid Glass tuning).

use crate::types::{LiquidGlassUniforms, PerformanceProfile};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

/// Keymap specification applied to `furryties-compositor` via XKB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeymapSpec {
    pub layout: String,
    pub variant: String,
    pub model: String,
    pub options: Vec<String>,
    pub repeat_rate: u16,
    pub repeat_delay_ms: u16,
}

impl Default for KeymapSpec {
    fn default() -> Self {
        Self {
            layout: "ch".to_string(),
            variant: "fr".to_string(),
            model: "pc105".to_string(),
            options: vec!["caps:escape".to_string()],
            repeat_rate: 35,
            repeat_delay_ms: 250,
        }
    }
}

/// Live Liquid Glass shader parameter patch broadcast across compositor & apps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlassParamsUpdate {
    pub blur_radius: Option<f32>,
    pub refraction_ior: Option<f32>,
    pub chromatic_offset: Option<f32>,
    pub tint_alpha: Option<f32>,
    pub corner_radius: Option<f32>,
    pub rim_intensity: Option<f32>,
    pub noise_grain: Option<f32>,
}

impl GlassParamsUpdate {
    /// Applies non-`None` overrides onto an existing [`LiquidGlassUniforms`] struct,
    /// clamping each parameter into physically valid shader bounds.
    pub fn apply_to(&self, uniforms: &mut LiquidGlassUniforms) {
        if let Some(blur) = self.blur_radius {
            uniforms.blur_radius = blur.clamp(0.0, 64.0);
        }
        if let Some(ior) = self.refraction_ior {
            uniforms.refraction_ior = ior.clamp(1.0, 2.2);
        }
        if let Some(chroma) = self.chromatic_offset {
            uniforms.chromatic_offset = chroma.clamp(0.0, 0.03);
        }
        if let Some(alpha) = self.tint_alpha {
            uniforms.tint_rgba[3] = alpha.clamp(0.15, 0.95);
        }
        if let Some(radius) = self.corner_radius {
            uniforms.corner_radius = radius.clamp(0.0, 48.0);
        }
        if let Some(rim) = self.rim_intensity {
            uniforms.specular_rim_rgba[3] = rim.clamp(0.0, 1.0);
        }
    }
}

/// Power supply / battery telemetry sample from `/sys/class/power_supply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BatteryMetrics {
    pub present: bool,
    pub device_name: String,
    pub status: String,
    pub capacity_percent: f32,
    pub power_watts: f32,
    pub voltage_volts: f32,
    pub time_to_empty_mins: Option<u32>,
    pub time_to_full_mins: Option<u32>,
    pub cycle_count: Option<u32>,
}

/// Fan speed reading from Linux `hwmon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FanReading {
    pub label: String,
    pub rpm: u32,
    pub max_rpm: Option<u32>,
    pub pwm_percent: Option<f32>,
}

/// Full thermal & fan telemetry snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ThermalReport {
    pub timestamp: DateTime<Utc>,
    pub zones: Vec<crate::metrics_types::ThermalZone>,
    pub fans: Vec<FanReading>,
    pub highest_temp_c: f32,
    pub throttling_detected: bool,
}

/// Extended per-block-device I/O statistics including IOPS and queue depth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskReport {
    pub timestamp: DateTime<Utc>,
    pub devices: Vec<crate::metrics_types::DiskDeviceMetrics>,
    pub total_read_kib_s: f64,
    pub total_write_kib_s: f64,
}

/// Package repository origin for `furryties-pkg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PackageSource {
    #[default]
    OfficialRepo,
    Aur,
    LocalFile,
    FurrytiesRepo,
}

/// Query filter sent via `Request::QueryPackages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PackageQuery {
    pub pattern: String,
    pub installed_only: bool,
    pub updates_only: bool,
    pub orphans_only: bool,
    pub include_aur: bool,
    pub limit: usize,
}

/// Compact package descriptor returned over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageRecord {
    pub name: String,
    pub version: String,
    pub available_version: Option<String>,
    pub description: String,
    pub source: PackageSource,
    pub installed: bool,
    pub installed_size_bytes: u64,
    pub depends: Vec<String>,
    pub groups: Vec<String>,
}

/// Operation kind in a package transaction plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackageActionKind {
    Install,
    Upgrade,
    Remove,
    Reinstall,
    RollbackSnapshot,
}

/// High-level package transaction summary broadcast on completion or dry-run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageTransactionSummary {
    pub transaction_id: Uuid,
    pub action: PackageActionKind,
    pub packages: Vec<String>,
    pub snapshot_name: Option<String>,
    pub download_bytes: u64,
    pub net_install_delta_bytes: i64,
    pub dry_run: bool,
    pub succeeded: bool,
    pub message: String,
}

/// Bincode- and JSON-compatible typed configuration value for `furryties-settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SettingValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    StringList(Vec<String>),
}

impl From<bool> for SettingValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i64> for SettingValue {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<f64> for SettingValue {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

impl From<String> for SettingValue {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

impl From<&str> for SettingValue {
    fn from(v: &str) -> Self {
        Self::Text(v.to_string())
    }
}

impl From<Vec<String>> for SettingValue {
    fn from(v: Vec<String>) -> Self {
        Self::StringList(v)
    }
}

/// Versioned settings update patch exchanged with `furryties-settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsPatch {
    pub schema_version: u32,
    pub section: String,
    pub values: BTreeMap<String, SettingValue>,
    pub persist: bool,
}

impl SettingsPatch {
    pub fn new(section: impl Into<String>, persist: bool) -> Self {
        Self {
            schema_version: 1,
            section: section.into(),
            values: BTreeMap::new(),
            persist,
        }
    }

    pub fn with_value(mut self, key: impl Into<String>, value: impl Into<SettingValue>) -> Self {
        self.values.insert(key.into(), value.into());
        self
    }
}

/// Snapshot of active system settings returned by `Request::GetSettings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsSnapshot {
    pub schema_version: u32,
    pub profile: PerformanceProfile,
    pub keymap: KeymapSpec,
    pub glass: LiquidGlassUniforms,
    pub dark_mode: bool,
    pub seed_hex: String,
    pub wallpaper: Option<PathBuf>,
    pub sections: BTreeMap<String, BTreeMap<String, SettingValue>>,
    pub updated_at: DateTime<Utc>,
}

impl Default for SettingsSnapshot {
    fn default() -> Self {
        Self {
            schema_version: 1,
            profile: PerformanceProfile::DevAi,
            keymap: KeymapSpec::default(),
            glass: LiquidGlassUniforms::default(),
            dark_mode: true,
            seed_hex: "#6750A4".to_string(),
            wallpaper: None,
            sections: BTreeMap::new(),
            updated_at: Utc::now(),
        }
    }
}

/// Role in an AI chat prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiRole {
    System,
    User,
    Assistant,
    Tool,
}

/// Single conversational message sent to `furryties-ai`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiMessage {
    pub role: AiRole,
    pub content: String,
}

/// Prompt request dispatched to `furryties-ai` over IPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiPromptRequest {
    pub session_id: Uuid,
    pub model: String,
    pub messages: Vec<AiMessage>,
    pub include_system_context: bool,
    pub allow_tool_calls: bool,
    pub temperature: f32,
    pub max_tokens: u32,
}

impl AiPromptRequest {
    pub fn simple(model: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            session_id: Uuid::new_v4(),
            model: model.into(),
            messages: vec![AiMessage {
                role: AiRole::User,
                content: prompt.into(),
            }],
            include_system_context: true,
            allow_tool_calls: true,
            temperature: 0.35,
            max_tokens: 2048,
        }
    }
}

/// Streaming token chunk emitted by `furryties-ai` as an `Event::AiStreamChunk`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiStreamChunkPayload {
    pub session_id: Uuid,
    pub sequence: u64,
    pub model: String,
    pub delta: String,
    pub done: bool,
    pub tokens_per_sec: Option<f32>,
    pub tool_call: Option<String>,
    pub error: Option<String>,
}

/// Local Ollama model metadata exposed over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModelInfo {
    pub name: String,
    pub size_bytes: u64,
    pub parameter_size: String,
    pub quantization: String,
    pub family: String,
}

/// Request to open a file/location in `furryties-code`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeOpenRequest {
    pub path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub focus_window: bool,
}

/// Diagnostic severity for `furryties-code` LSP summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticLevel {
    Error,
    Warning,
    Information,
    Hint,
}

/// Compact LSP diagnostic broadcast for shell/status integrations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeDiagnosticSummary {
    pub workspace_root: PathBuf,
    pub file_path: PathBuf,
    pub errors: u32,
    pub warnings: u32,
    pub top_message: Option<String>,
    pub top_level: Option<DiagnosticLevel>,
}

/// Process credentials extracted via `SO_PEERCRED` on Unix domain sockets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerCredentials {
    pub uid: u32,
    pub gid: u32,
    pub pid: Option<i32>,
}

/// Heartbeat and link quality report for IPC client diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientHealthReport {
    pub connected: bool,
    pub reconnect_attempts: u64,
    pub in_flight_requests: usize,
    pub last_rtt_ms: Option<f64>,
    pub avg_rtt_ms: Option<f64>,
    pub frames_sent: u64,
    pub frames_received: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

impl Default for ClientHealthReport {
    fn default() -> Self {
        Self {
            connected: false,
            reconnect_attempts: 0,
            in_flight_requests: 0,
            last_rtt_ms: None,
            avg_rtt_ms: None,
            frames_sent: 0,
            frames_received: 0,
            bytes_sent: 0,
            bytes_received: 0,
        }
    }
}

/// Explicit UI/daemon resource state machine shared across FurrytiesOS crates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "kebab-case")]
pub enum ServiceState<T> {
    Loading,
    Empty,
    Ready(T),
    HardwareFallback { data: T, reason: String },
    Error(String),
}

impl<T> ServiceState<T> {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_) | Self::HardwareFallback { .. })
    }

    pub fn as_ref_data(&self) -> Option<&T> {
        match self {
            Self::Ready(v) | Self::HardwareFallback { data: v, .. } => Some(v),
            _ => None,
        }
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(msg) => Some(msg.as_str()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_patch_clamps_physical_bounds() {
        let mut uniforms = LiquidGlassUniforms::default();
        let patch = GlassParamsUpdate {
            blur_radius: Some(999.0),
            refraction_ior: Some(0.2),
            chromatic_offset: Some(0.5),
            tint_alpha: Some(0.01),
            corner_radius: Some(-5.0),
            rim_intensity: Some(3.0),
            noise_grain: Some(0.04),
        };
        patch.apply_to(&mut uniforms);
        assert_eq!(uniforms.blur_radius, 64.0);
        assert_eq!(uniforms.refraction_ior, 1.0);
        assert_eq!(uniforms.chromatic_offset, 0.03);
        assert_eq!(uniforms.tint_rgba[3], 0.15);
        assert_eq!(uniforms.corner_radius, 0.0);
        assert_eq!(uniforms.specular_rim_rgba[3], 1.0);
    }

    #[test]
    fn keymap_defaults_to_swiss_french() {
        let km = KeymapSpec::default();
        assert_eq!(km.layout, "ch");
        assert_eq!(km.variant, "fr");
    }

    #[test]
    fn service_state_accessors() {
        let loading: ServiceState<u32> = ServiceState::Loading;
        assert!(!loading.is_ready());
        assert_eq!(loading.as_ref_data(), None);

        let fallback = ServiceState::HardwareFallback {
            data: 42u32,
            reason: "drm sysfs fallback".into(),
        };
        assert!(fallback.is_ready());
        assert_eq!(fallback.as_ref_data(), Some(&42));
    }
}
