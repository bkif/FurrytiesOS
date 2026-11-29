//! Power management, CPU governor/EPP, ZRAM swap ratio, NVIDIA power cap, and idle timeouts.

use furryties_ipc::app_types::SettingValue;
use furryties_ipc::types::PerformanceProfile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Complete Power, Thermal & Performance Profile settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerSettings {
    pub active_profile: PerformanceProfile,
    pub auto_silent_on_battery: bool,
    pub battery_charge_limit_pct: u8,
    pub screen_dim_secs: u32,
    pub screen_off_secs: u32,
    pub suspend_ac_mins: u32,
    pub suspend_battery_mins: u32,
    pub zram_enabled: bool,
    pub zram_ram_fraction: f32,
    pub zram_algorithm: String,
    pub gpu_power_limit_watts: Option<u16>,
    pub cpu_boost_enabled: bool,
}

impl Default for PowerSettings {
    fn default() -> Self {
        Self {
            active_profile: PerformanceProfile::DevAi,
            auto_silent_on_battery: true,
            battery_charge_limit_pct: 80,
            screen_dim_secs: 180,
            screen_off_secs: 600,
            suspend_ac_mins: 0, // disabled on AC by default for AI/compile jobs
            suspend_battery_mins: 20,
            zram_enabled: true,
            zram_ram_fraction: 0.5,
            zram_algorithm: "zstd".to_string(),
            gpu_power_limit_watts: None,
            cpu_boost_enabled: true,
        }
    }
}

impl PowerSettings {
    pub fn sanitize(&mut self) {
        self.battery_charge_limit_pct = self.battery_charge_limit_pct.clamp(50, 100);
        self.screen_dim_secs = self.screen_dim_secs.clamp(30, 3600);
        self.screen_off_secs = self.screen_off_secs.max(self.screen_dim_secs).min(7200);
        self.suspend_ac_mins = self.suspend_ac_mins.min(480);
        self.suspend_battery_mins = self.suspend_battery_mins.min(240);
        self.zram_ram_fraction = self.zram_ram_fraction.clamp(0.1, 1.5);
        if !matches!(self.zram_algorithm.as_str(), "zstd" | "lz4" | "lzo-rle") {
            self.zram_algorithm = "zstd".to_string();
        }
        if let Some(w) = self.gpu_power_limit_watts {
            self.gpu_power_limit_watts = Some(w.clamp(60, 600));
        }
    }

    pub fn recommended_cpu_governor(&self) -> &'static str {
        match self.active_profile {
            PerformanceProfile::Gaming => "performance",
            PerformanceProfile::DevAi => "schedutil",
            PerformanceProfile::Silent => "powersave",
        }
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert(
            "active_profile".into(),
            SettingValue::Text(self.active_profile.to_string()),
        );
        m.insert(
            "auto_silent_on_battery".into(),
            SettingValue::Bool(self.auto_silent_on_battery),
        );
        m.insert(
            "battery_charge_limit_pct".into(),
            SettingValue::Int(self.battery_charge_limit_pct as i64),
        );
        m.insert(
            "screen_off_secs".into(),
            SettingValue::Int(self.screen_off_secs as i64),
        );
        m.insert("zram_enabled".into(), SettingValue::Bool(self.zram_enabled));
        m.insert(
            "zram_ram_fraction".into(),
            SettingValue::Float(self.zram_ram_fraction as f64),
        );
        m.insert(
            "zram_algorithm".into(),
            SettingValue::Text(self.zram_algorithm.clone()),
        );
        m.insert(
            "cpu_boost_enabled".into(),
            SettingValue::Bool(self.cpu_boost_enabled),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("active_profile", SettingValue::Text(s)) => {
                    if let Ok(p) = s.parse::<PerformanceProfile>() {
                        self.active_profile = p;
                    }
                }
                ("auto_silent_on_battery", SettingValue::Bool(b)) => {
                    self.auto_silent_on_battery = *b;
                }
                ("battery_charge_limit_pct", SettingValue::Int(n)) => {
                    self.battery_charge_limit_pct = (*n).clamp(50, 100) as u8;
                }
                ("screen_off_secs", SettingValue::Int(n)) => {
                    self.screen_off_secs = (*n).clamp(30, 7200) as u32;
                }
                ("zram_enabled", SettingValue::Bool(b)) => self.zram_enabled = *b,
                ("zram_ram_fraction", SettingValue::Float(f)) => self.zram_ram_fraction = *f as f32,
                ("zram_algorithm", SettingValue::Text(s)) => self.zram_algorithm = s.clone(),
                ("cpu_boost_enabled", SettingValue::Bool(b)) => self.cpu_boost_enabled = *b,
                _ => {}
            }
        }
        self.sanitize();
    }
}
