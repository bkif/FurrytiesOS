//! PipeWire / WirePlumber audio routing, quantum/latency, and microphone DSP settings schema.

use furryties_ipc::app_types::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// PipeWire buffer quantum / latency preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PipeWireLatencyProfile {
    StudioLowLatency, // 48 kHz / 64 samples (~1.33 ms)
    #[default]
    Balanced, // 48 kHz / 256 samples (~5.33 ms)
    PowerSaving, // 48 kHz / 1024 samples (~21.3 ms)
}

impl PipeWireLatencyProfile {
    pub fn quantum(self) -> u32 {
        match self {
            Self::StudioLowLatency => 64,
            Self::Balanced => 256,
            Self::PowerSaving => 1024,
        }
    }

    pub fn sample_rate_hz(self) -> u32 {
        48_000
    }

    pub fn latency_ms(self) -> f32 {
        (self.quantum() as f32 / self.sample_rate_hz() as f32) * 1000.0
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StudioLowLatency => "studio-low-latency",
            Self::Balanced => "balanced",
            Self::PowerSaving => "power-saving",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "studio" | "studio-low-latency" | "low-latency" => Self::StudioLowLatency,
            "power-saving" | "powersave" => Self::PowerSaving,
            _ => Self::Balanced,
        }
    }
}

/// Complete PipeWire Audio & Microphone settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSettings {
    pub default_sink: String,
    pub default_source: String,
    pub output_volume_pct: f32,
    pub output_muted: bool,
    pub allow_overamplification: bool,
    pub input_gain_pct: f32,
    pub input_muted: bool,
    pub mic_rnnoise_suppression: bool,
    pub latency_profile: PipeWireLatencyProfile,
    pub sample_rate_hz: u32,
    pub per_app_volumes: BTreeMap<String, f32>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            default_sink: "@DEFAULT_AUDIO_SINK@".to_string(),
            default_source: "@DEFAULT_AUDIO_SOURCE@".to_string(),
            output_volume_pct: 65.0,
            output_muted: false,
            allow_overamplification: false,
            input_gain_pct: 80.0,
            input_muted: false,
            mic_rnnoise_suppression: true,
            latency_profile: PipeWireLatencyProfile::Balanced,
            sample_rate_hz: 48_000,
            per_app_volumes: BTreeMap::new(),
        }
    }
}

impl AudioSettings {
    pub fn sanitize(&mut self) {
        let max_vol = if self.allow_overamplification {
            150.0
        } else {
            100.0
        };
        self.output_volume_pct = self.output_volume_pct.clamp(0.0, max_vol);
        self.input_gain_pct = self.input_gain_pct.clamp(0.0, 125.0);
        if !matches!(self.sample_rate_hz, 44_100 | 48_000 | 96_000 | 192_000) {
            self.sample_rate_hz = 48_000;
        }
        for v in self.per_app_volumes.values_mut() {
            *v = v.clamp(0.0, max_vol);
        }
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert("default_sink".into(), SettingValue::Text(self.default_sink.clone()));
        m.insert(
            "default_source".into(),
            SettingValue::Text(self.default_source.clone()),
        );
        m.insert(
            "output_volume_pct".into(),
            SettingValue::Float(self.output_volume_pct as f64),
        );
        m.insert("output_muted".into(), SettingValue::Bool(self.output_muted));
        m.insert(
            "allow_overamplification".into(),
            SettingValue::Bool(self.allow_overamplification),
        );
        m.insert(
            "input_gain_pct".into(),
            SettingValue::Float(self.input_gain_pct as f64),
        );
        m.insert("input_muted".into(), SettingValue::Bool(self.input_muted));
        m.insert(
            "mic_rnnoise_suppression".into(),
            SettingValue::Bool(self.mic_rnnoise_suppression),
        );
        m.insert(
            "latency_profile".into(),
            SettingValue::Text(self.latency_profile.as_str().into()),
        );
        m.insert(
            "sample_rate_hz".into(),
            SettingValue::Int(self.sample_rate_hz as i64),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("default_sink", SettingValue::Text(s)) => self.default_sink = s.clone(),
                ("default_source", SettingValue::Text(s)) => self.default_source = s.clone(),
                ("output_volume_pct", SettingValue::Float(f)) => self.output_volume_pct = *f as f32,
                ("output_muted", SettingValue::Bool(b)) => self.output_muted = *b,
                ("allow_overamplification", SettingValue::Bool(b)) => {
                    self.allow_overamplification = *b;
                }
                ("input_gain_pct", SettingValue::Float(f)) => self.input_gain_pct = *f as f32,
                ("input_muted", SettingValue::Bool(b)) => self.input_muted = *b,
                ("mic_rnnoise_suppression", SettingValue::Bool(b)) => {
                    self.mic_rnnoise_suppression = *b;
                }
                ("latency_profile", SettingValue::Text(s)) => {
                    self.latency_profile = PipeWireLatencyProfile::from_str_lossy(s);
                }
                ("sample_rate_hz", SettingValue::Int(n)) => {
                    self.sample_rate_hz = (*n).clamp(44_100, 192_000) as u32;
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}
