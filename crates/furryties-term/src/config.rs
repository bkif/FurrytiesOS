//! Persistent configuration for `furryties-term`: typography, Liquid Glass backdrop
//! opacity/blur, cursor kinematics, scrollback limits, and keybind overrides.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Visual shape of the terminal cursor (matches DECSCUSR `CSI Ps SP q`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CursorStyle {
    #[default]
    Block,
    Beam,
    Underline,
}

/// Terminal bell feedback policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BellMode {
    #[default]
    VisualFlash,
    UrgentHint,
    Silent,
}

/// Complete user configuration for `furryties-term`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalConfig {
    pub font_family: String,
    pub font_size_px: f32,
    pub line_height: f32,
    pub padding_px: f32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub cursor_blink_ms: u32,
    pub scrollback_lines: usize,
    pub glass_opacity: f32,
    pub glass_blur_px: f32,
    pub bell_mode: BellMode,
    pub copy_on_select: bool,
    pub confirm_close_running: bool,
    pub default_shell: Option<String>,
    pub env_overrides: BTreeMap<String, String>,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font_family: "JetBrainsMono Nerd Font".into(),
            font_size_px: 14.0,
            line_height: 1.25,
            padding_px: 10.0,
            cursor_style: CursorStyle::Beam,
            cursor_blink: true,
            cursor_blink_ms: 540,
            scrollback_lines: 10_000,
            glass_opacity: 0.78,
            glass_blur_px: 18.0,
            bell_mode: BellMode::VisualFlash,
            copy_on_select: false,
            confirm_close_running: true,
            default_shell: None,
            env_overrides: BTreeMap::new(),
        }
    }
}

impl TerminalConfig {
    /// Clamps numeric fields into safe rendering and memory bounds.
    pub fn validate(&mut self) {
        self.font_size_px = self.font_size_px.clamp(8.0, 48.0);
        self.line_height = self.line_height.clamp(1.0, 2.2);
        self.padding_px = self.padding_px.clamp(0.0, 48.0);
        self.cursor_blink_ms = self.cursor_blink_ms.clamp(150, 2000);
        self.scrollback_lines = self.scrollback_lines.clamp(500, 100_000);
        self.glass_opacity = self.glass_opacity.clamp(0.25, 1.0);
        self.glass_blur_px = self.glass_blur_px.clamp(0.0, 48.0);
    }

    pub fn resolved_shell(&self) -> String {
        self.default_shell
            .clone()
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| "/bin/bash".into())
    }

    /// Computes approximate monospace cell `(width_px, height_px)` from font settings.
    pub fn cell_metrics(&self) -> (f32, f32) {
        let cell_w = (self.font_size_px * 0.6).round().max(6.0);
        let cell_h = (self.font_size_px * self.line_height).round().max(10.0);
        (cell_w, cell_h)
    }

    pub fn default_config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("/etc"))
            .join("furryties")
            .join("term.json")
    }

    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        cfg.validate();
        cfg
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut copy = self.clone();
        copy.validate();
        fs::write(path, serde_json::to_string_pretty(&copy)?)?;
        Ok(())
    }
}
