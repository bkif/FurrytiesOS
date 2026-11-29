//! Gaming optimization settings schema (GameMode, MangoHud, Gamescope, Proton, VRR).

use furryties_ipc::app_types::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// MangoHud HUD verbosity preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MangoHudPreset {
    Off,
    FpsOnly,
    #[default]
    CompactHorizontal,
    FullTelemetry,
}

impl MangoHudPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::FpsOnly => "fps-only",
            Self::CompactHorizontal => "compact-horizontal",
            Self::FullTelemetry => "full-telemetry",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Self::Off,
            "fps" | "fps-only" => Self::FpsOnly,
            "full" | "full-telemetry" => Self::FullTelemetry,
            _ => Self::CompactHorizontal,
        }
    }
}

/// Complete Gaming & Frame-Pacing settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamingSettings {
    pub gamemode_auto: bool,
    pub mangohud_preset: MangoHudPreset,
    pub gamescope_enabled: bool,
    pub gamescope_fsr_upscaling: bool,
    pub gamescope_fps_limit: u32,
    pub auto_vrr_fullscreen: bool,
    pub default_proton_version: String,
    pub steam_shader_precaching: bool,
    pub inhibit_compositor_blur_in_game: bool,
}

impl Default for GamingSettings {
    fn default() -> Self {
        Self {
            gamemode_auto: true,
            mangohud_preset: MangoHudPreset::CompactHorizontal,
            gamescope_enabled: false,
            gamescope_fsr_upscaling: true,
            gamescope_fps_limit: 0, // uncapped
            auto_vrr_fullscreen: true,
            default_proton_version: "GE-Proton9-20".to_string(),
            steam_shader_precaching: true,
            inhibit_compositor_blur_in_game: true,
        }
    }
}

impl GamingSettings {
    pub fn sanitize(&mut self) {
        self.gamescope_fps_limit = self.gamescope_fps_limit.min(540);
        if self.default_proton_version.trim().is_empty() {
            self.default_proton_version = "GE-Proton9-20".to_string();
        }
    }

    /// Generates recommended Steam launch command prefix from current gaming settings.
    pub fn build_launch_prefix(&self) -> String {
        let mut parts = Vec::new();
        if self.gamemode_auto {
            parts.push("gamemoderun".to_string());
        }
        if self.mangohud_preset != MangoHudPreset::Off {
            parts.push("mangohud".to_string());
        }
        if self.gamescope_enabled {
            let mut gs = "gamescope -f".to_string();
            if self.gamescope_fsr_upscaling {
                gs.push_str(" -U");
            }
            if self.gamescope_fps_limit > 0 {
                gs.push_str(&format!(" -r {}", self.gamescope_fps_limit));
            }
            gs.push_str(" --");
            parts.push(gs);
        }
        parts.push("%command%".to_string());
        parts.join(" ")
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert("gamemode_auto".into(), SettingValue::Bool(self.gamemode_auto));
        m.insert(
            "mangohud_preset".into(),
            SettingValue::Text(self.mangohud_preset.as_str().into()),
        );
        m.insert(
            "gamescope_enabled".into(),
            SettingValue::Bool(self.gamescope_enabled),
        );
        m.insert(
            "gamescope_fps_limit".into(),
            SettingValue::Int(self.gamescope_fps_limit as i64),
        );
        m.insert(
            "auto_vrr_fullscreen".into(),
            SettingValue::Bool(self.auto_vrr_fullscreen),
        );
        m.insert(
            "default_proton_version".into(),
            SettingValue::Text(self.default_proton_version.clone()),
        );
        m.insert(
            "inhibit_compositor_blur_in_game".into(),
            SettingValue::Bool(self.inhibit_compositor_blur_in_game),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("gamemode_auto", SettingValue::Bool(b)) => self.gamemode_auto = *b,
                ("mangohud_preset", SettingValue::Text(s)) => {
                    self.mangohud_preset = MangoHudPreset::from_str_lossy(s);
                }
                ("gamescope_enabled", SettingValue::Bool(b)) => self.gamescope_enabled = *b,
                ("gamescope_fps_limit", SettingValue::Int(n)) => {
                    self.gamescope_fps_limit = (*n).clamp(0, 540) as u32;
                }
                ("auto_vrr_fullscreen", SettingValue::Bool(b)) => self.auto_vrr_fullscreen = *b,
                ("default_proton_version", SettingValue::Text(s)) => {
                    self.default_proton_version = s.clone();
                }
                ("inhibit_compositor_blur_in_game", SettingValue::Bool(b)) => {
                    self.inhibit_compositor_blur_in_game = *b;
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}
