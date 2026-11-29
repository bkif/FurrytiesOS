//! Multi-monitor display layout, VRR/HDR, fractional scaling, and Night Light settings schema.

use furryties_ipc::app_types::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Wayland output rotation / flip transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OutputTransform {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
}

impl OutputTransform {
    pub fn degrees(self) -> u16 {
        match self {
            Self::Normal => 0,
            Self::Rotate90 => 90,
            Self::Rotate180 => 180,
            Self::Rotate270 => 270,
        }
    }
}

/// Adaptive Sync / Variable Refresh Rate policy per output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VrrPolicy {
    Off,
    #[default]
    FullscreenOnly,
    AlwaysOn,
}

impl VrrPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::FullscreenOnly => "fullscreen-only",
            Self::AlwaysOn => "always-on",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" => Self::Off,
            "always" | "always-on" | "on" => Self::AlwaysOn,
            _ => Self::FullscreenOnly,
        }
    }
}

/// Configuration for a single physical monitor output (e.g. `DP-1`, `HDMI-A-1`, `eDP-1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputConfig {
    pub name: String,
    pub enabled: bool,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f32,
    pub scale: f32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub transform: OutputTransform,
    pub vrr: VrrPolicy,
    pub hdr_enabled: bool,
    pub sdr_brightness_nits: u16,
}

impl OutputConfig {
    pub fn default_primary() -> Self {
        Self {
            name: "DP-1".to_string(),
            enabled: true,
            primary: true,
            width: 2560,
            height: 1440,
            refresh_hz: 165.0,
            scale: 1.0,
            pos_x: 0,
            pos_y: 0,
            transform: OutputTransform::Normal,
            vrr: VrrPolicy::FullscreenOnly,
            hdr_enabled: false,
            sdr_brightness_nits: 250,
        }
    }

    pub fn sanitize(&mut self) {
        self.width = self.width.clamp(640, 15360);
        self.height = self.height.clamp(480, 8640);
        self.refresh_hz = self.refresh_hz.clamp(24.0, 540.0);
        self.scale = (self.scale.clamp(0.5, 4.0) * 4.0).round() / 4.0;
        self.sdr_brightness_nits = self.sdr_brightness_nits.clamp(80, 1000);
    }

    pub fn logical_size(&self) -> (u32, u32) {
        let lw = ((self.width as f32) / self.scale).round() as u32;
        let lh = ((self.height as f32) / self.scale).round() as u32;
        match self.transform {
            OutputTransform::Rotate90 | OutputTransform::Rotate270 => (lh, lw),
            _ => (lw, lh),
        }
    }
}

/// Complete Display & Night Light settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplaySettings {
    pub outputs: Vec<OutputConfig>,
    pub fractional_scaling: bool,
    pub night_light_enabled: bool,
    pub night_light_temp_k: u16,
    pub night_light_start_hour: u8,
    pub night_light_end_hour: u8,
    pub tear_free_direct_scanout: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            outputs: vec![OutputConfig::default_primary()],
            fractional_scaling: true,
            night_light_enabled: false,
            night_light_temp_k: 4000,
            night_light_start_hour: 21,
            night_light_end_hour: 7,
            tear_free_direct_scanout: true,
        }
    }
}

impl DisplaySettings {
    pub fn sanitize(&mut self) {
        if self.outputs.is_empty() {
            self.outputs.push(OutputConfig::default_primary());
        }
        for out in &mut self.outputs {
            out.sanitize();
        }
        if !self.outputs.iter().any(|o| o.primary && o.enabled) {
            if let Some(first) = self.outputs.iter_mut().find(|o| o.enabled) {
                first.primary = true;
            }
        }
        self.night_light_temp_k = self.night_light_temp_k.clamp(2000, 6500);
        self.night_light_start_hour = self.night_light_start_hour.min(23);
        self.night_light_end_hour = self.night_light_end_hour.min(23);
    }

    /// Computes total virtual desktop bounding rectangle across all enabled outputs.
    pub fn total_canvas_bounds(&self) -> (i32, i32, i32, i32) {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for out in self.outputs.iter().filter(|o| o.enabled) {
            let (w, h) = out.logical_size();
            min_x = min_x.min(out.pos_x);
            min_y = min_y.min(out.pos_y);
            max_x = max_x.max(out.pos_x + w as i32);
            max_y = max_y.max(out.pos_y + h as i32);
        }
        if min_x == i32::MAX {
            (0, 0, 1920, 1080)
        } else {
            (min_x, min_y, max_x - min_x, max_y - min_y)
        }
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert(
            "fractional_scaling".into(),
            SettingValue::Bool(self.fractional_scaling),
        );
        m.insert(
            "night_light_enabled".into(),
            SettingValue::Bool(self.night_light_enabled),
        );
        m.insert(
            "night_light_temp_k".into(),
            SettingValue::Int(self.night_light_temp_k as i64),
        );
        m.insert(
            "tear_free_direct_scanout".into(),
            SettingValue::Bool(self.tear_free_direct_scanout),
        );
        if let Some(primary) = self.outputs.iter().find(|o| o.primary).or(self.outputs.first()) {
            m.insert("primary_output".into(), SettingValue::Text(primary.name.clone()));
            m.insert("primary_scale".into(), SettingValue::Float(primary.scale as f64));
            m.insert(
                "primary_refresh_hz".into(),
                SettingValue::Float(primary.refresh_hz as f64),
            );
            m.insert("primary_vrr".into(), SettingValue::Text(primary.vrr.as_str().into()));
            m.insert("primary_hdr".into(), SettingValue::Bool(primary.hdr_enabled));
        }
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("fractional_scaling", SettingValue::Bool(b)) => self.fractional_scaling = *b,
                ("night_light_enabled", SettingValue::Bool(b)) => self.night_light_enabled = *b,
                ("night_light_temp_k", SettingValue::Int(n)) => {
                    self.night_light_temp_k = (*n).clamp(2000, 6500) as u16;
                }
                ("tear_free_direct_scanout", SettingValue::Bool(b)) => {
                    self.tear_free_direct_scanout = *b;
                }
                ("primary_scale", SettingValue::Float(f)) => {
                    if let Some(p) = self.outputs.iter_mut().find(|o| o.primary) {
                        p.scale = *f as f32;
                    }
                }
                ("primary_vrr", SettingValue::Text(s)) => {
                    if let Some(p) = self.outputs.iter_mut().find(|o| o.primary) {
                        p.vrr = VrrPolicy::from_str_lossy(s);
                    }
                }
                ("primary_hdr", SettingValue::Bool(b)) => {
                    if let Some(p) = self.outputs.iter_mut().find(|o| o.primary) {
                        p.hdr_enabled = *b;
                    }
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}
