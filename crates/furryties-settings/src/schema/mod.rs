//! Versioned FurrytiesOS system settings schema with validation, diffing, atomic JSON persistence,
//! schema migration, per-section resets, and bidirectional `furryties-ipc` synchronization.

pub mod appearance;
pub mod audio;
pub mod dev_ai;
pub mod display;
pub mod gaming;
pub mod input;
pub mod network;
pub mod power;

pub use appearance::{
    builtin_wallpaper_presets, preset_for_wallpaper_path, AppearanceSettings,
    BuiltinWallpaperPreset, ContrastSetting, ThemeVariantSetting,
};
pub use audio::{AudioSettings, PipeWireLatencyProfile};
pub use dev_ai::DevAiSettings;
pub use display::{DisplaySettings, OutputConfig, OutputTransform, VrrPolicy};
pub use gaming::{GamingSettings, MangoHudPreset};
pub use input::{InputSettings, KeymapPreset, PointerAccelProfile};
pub use network::{BluetoothAudioCodec, DnsProvider, NetworkSettings};
pub use power::PowerSettings;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use furryties_ipc::app_types::{SettingValue, SettingsPatch, SettingsSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Single changed key between two [`FurrytiesSettings`] states.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingDiff {
    pub section: String,
    pub key: String,
    pub old_value: SettingValue,
    pub new_value: SettingValue,
}

/// Complete, strongly-typed FurrytiesOS configuration persisted at `~/.config/furryties/settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FurrytiesSettings {
    pub schema_version: u32,
    pub updated_at: DateTime<Utc>,
    pub appearance: AppearanceSettings,
    pub display: DisplaySettings,
    pub input: InputSettings,
    pub network: NetworkSettings,
    pub audio: AudioSettings,
    pub power: PowerSettings,
    pub gaming: GamingSettings,
    pub dev_ai: DevAiSettings,
}

impl Default for FurrytiesSettings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            updated_at: Utc::now(),
            appearance: AppearanceSettings::default(),
            display: DisplaySettings::default(),
            input: InputSettings::default(),
            network: NetworkSettings::default(),
            audio: AudioSettings::default(),
            power: PowerSettings::default(),
            gaming: GamingSettings::default(),
            dev_ai: DevAiSettings::default(),
        }
    }
}

impl FurrytiesSettings {
    /// Sanitizes and clamps every field across all 8 sections.
    pub fn sanitize(&mut self) {
        if self.schema_version == 0 || self.schema_version > CURRENT_SCHEMA_VERSION {
            self.schema_version = CURRENT_SCHEMA_VERSION;
        }
        self.appearance.sanitize();
        self.display.sanitize();
        self.input.sanitize();
        self.network.sanitize();
        self.audio.sanitize();
        self.power.sanitize();
        self.gaming.sanitize();
        self.dev_ai.sanitize();
    }

    /// Resets a single named section back to FurrytiesOS defaults. Returns `false` if unknown.
    pub fn reset_section(&mut self, section: &str) -> bool {
        match section.trim().to_ascii_lowercase().as_str() {
            "appearance" | "theme" | "glass" => self.appearance = AppearanceSettings::default(),
            "display" | "displays" => self.display = DisplaySettings::default(),
            "input" | "keyboard" | "mouse" => self.input = InputSettings::default(),
            "network" | "bluetooth" => self.network = NetworkSettings::default(),
            "audio" | "sound" => self.audio = AudioSettings::default(),
            "power" | "profiles" => self.power = PowerSettings::default(),
            "gaming" => self.gaming = GamingSettings::default(),
            "dev_ai" | "dev-ai" | "ai" => self.dev_ai = DevAiSettings::default(),
            "all" => *self = Self::default(),
            _ => return false,
        }
        self.updated_at = Utc::now();
        true
    }

    /// Exports all sections as nested maps matching `furryties-ipc` `SettingsSnapshot`.
    pub fn to_sections_map(&self) -> BTreeMap<String, BTreeMap<String, SettingValue>> {
        let mut sections = BTreeMap::new();
        sections.insert("appearance".into(), self.appearance.to_ipc_map());
        sections.insert("display".into(), self.display.to_ipc_map());
        sections.insert("input".into(), self.input.to_ipc_map());
        sections.insert("network".into(), self.network.to_ipc_map());
        sections.insert("audio".into(), self.audio.to_ipc_map());
        sections.insert("power".into(), self.power.to_ipc_map());
        sections.insert("gaming".into(), self.gaming.to_ipc_map());
        sections.insert("dev_ai".into(), self.dev_ai.to_ipc_map());
        sections
    }

    /// Converts into the shared IPC [`SettingsSnapshot`] contract.
    pub fn to_ipc_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            schema_version: self.schema_version,
            profile: self.power.active_profile,
            keymap: self.input.keymap.clone(),
            glass: self.appearance.glass,
            dark_mode: self.appearance.dark_mode,
            seed_hex: self.appearance.seed_hex.clone(),
            wallpaper: self.appearance.wallpaper.clone(),
            sections: self.to_sections_map(),
            updated_at: self.updated_at,
        }
    }

    /// Applies an incoming [`SettingsPatch`] from `furrytiesd` or another client.
    pub fn apply_patch(&mut self, patch: &SettingsPatch) -> bool {
        match patch.section.trim().to_ascii_lowercase().as_str() {
            "appearance" => self.appearance.apply_ipc_map(&patch.values),
            "display" => self.display.apply_ipc_map(&patch.values),
            "input" => self.input.apply_ipc_map(&patch.values),
            "network" => self.network.apply_ipc_map(&patch.values),
            "audio" => self.audio.apply_ipc_map(&patch.values),
            "power" => self.power.apply_ipc_map(&patch.values),
            "gaming" => self.gaming.apply_ipc_map(&patch.values),
            "dev_ai" | "dev-ai" => self.dev_ai.apply_ipc_map(&patch.values),
            _ => return false,
        }
        self.updated_at = Utc::now();
        true
    }

    /// Hydrates settings from an IPC [`SettingsSnapshot`].
    pub fn apply_snapshot(&mut self, snap: &SettingsSnapshot) {
        self.power.active_profile = snap.profile;
        self.input.keymap = snap.keymap.clone();
        self.appearance.glass = snap.glass;
        self.appearance.dark_mode = snap.dark_mode;
        self.appearance.seed_hex = snap.seed_hex.clone();
        self.appearance.wallpaper = snap.wallpaper.clone();
        for (sec, vals) in &snap.sections {
            let patch = SettingsPatch {
                schema_version: snap.schema_version,
                section: sec.clone(),
                values: vals.clone(),
                persist: false,
            };
            self.apply_patch(&patch);
        }
        self.sanitize();
    }

    /// Computes a structured diff between `self` (old) and `other` (new).
    pub fn diff(&self, other: &Self) -> Vec<SettingDiff> {
        let old_map = self.to_sections_map();
        let new_map = other.to_sections_map();
        let mut diffs = Vec::new();
        for (sec, new_vals) in &new_map {
            let old_vals = old_map.get(sec);
            for (k, new_v) in new_vals {
                let old_v = old_vals
                    .and_then(|m| m.get(k))
                    .cloned()
                    .unwrap_or(SettingValue::Null);
                if old_v != *new_v {
                    diffs.push(SettingDiff {
                        section: sec.clone(),
                        key: k.clone(),
                        old_value: old_v,
                        new_value: new_v.clone(),
                    });
                }
            }
        }
        diffs
    }

    /// Loads settings from JSON on disk with automatic v0->v1 migration and sanitization.
    pub fn load_from_file(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed reading settings from {}", path.display()))?;
        let mut parsed: Self = serde_json::from_str(&raw)
            .or_else(|_| migrate_legacy_json(&raw))
            .with_context(|| format!("failed parsing settings JSON from {}", path.display()))?;
        parsed.sanitize();
        Ok(parsed)
    }

    /// Atomically persists settings as formatted JSON (`write temp -> rename`).
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, payload).with_context(|| format!("failed writing {}", tmp.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("failed renaming to {}", path.display()))?;
        Ok(())
    }
}

/// Migrates partial/v0 JSON documents by overlaying recognized keys onto v1 defaults.
fn migrate_legacy_json(raw: &str) -> Result<FurrytiesSettings> {
    let val: serde_json::Value = serde_json::from_str(raw)?;
    let mut base = FurrytiesSettings::default();
    if let Some(obj) = val.as_object() {
        if let Some(dm) = obj.get("dark_mode").and_then(|v| v.as_bool()) {
            base.appearance.dark_mode = dm;
        }
        if let Some(hex) = obj.get("seed_hex").and_then(|v| v.as_str()) {
            base.appearance.seed_hex = hex.to_string();
        }
        if let Some(prof) = obj.get("profile").and_then(|v| v.as_str()) {
            if let Ok(p) = prof.parse() {
                base.power.active_profile = p;
            }
        }
        if let Some(layout) = obj.get("keymap_layout").and_then(|v| v.as_str()) {
            base.input.keymap.layout = layout.to_string();
        }
        if let Some(variant) = obj.get("keymap_variant").and_then(|v| v.as_str()) {
            base.input.keymap.variant = variant.to_string();
        }
    }
    base.schema_version = CURRENT_SCHEMA_VERSION;
    base.sanitize();
    Ok(base)
}
