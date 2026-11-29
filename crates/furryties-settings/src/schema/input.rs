//! Keyboard (XKB), mouse, touchpad, and compositor keybinding settings schema.

use furryties_ipc::app_types::{KeymapSpec, SettingValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Built-in XKB keyboard layout preset exposed in FurrytiesOS Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeymapPreset {
    pub id: String,
    pub label: String,
    pub layout: String,
    pub variant: String,
}

/// Mouse acceleration curve profile (`libinput`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PointerAccelProfile {
    #[default]
    Flat,
    Adaptive,
}

impl PointerAccelProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Adaptive => "adaptive",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("adaptive") {
            Self::Adaptive
        } else {
            Self::Flat
        }
    }
}

/// Complete Input & Keyboard settings section (defaults to Swiss-French `ch(fr)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputSettings {
    pub keymap: KeymapSpec,
    pub mouse_sensitivity: f32,
    pub mouse_accel_profile: PointerAccelProfile,
    pub mouse_natural_scroll: bool,
    pub touchpad_enabled: bool,
    pub touchpad_tap_to_click: bool,
    pub touchpad_natural_scroll: bool,
    pub touchpad_disable_while_typing: bool,
    pub touchpad_speed: f32,
    pub focus_follows_mouse: bool,
    pub keybinds: BTreeMap<String, String>,
}

impl Default for InputSettings {
    fn default() -> Self {
        let mut keybinds = BTreeMap::new();
        keybinds.insert("launcher".into(), "Super+Space".into());
        keybinds.insert("terminal".into(), "Super+Return".into());
        keybinds.insert("files".into(), "Super+E".into());
        keybinds.insert("code_editor".into(), "Super+C".into());
        keybinds.insert("ai_assistant".into(), "Super+A".into());
        keybinds.insert("settings".into(), "Super+Comma".into());
        keybinds.insert("close_window".into(), "Super+Q".into());
        keybinds.insert("toggle_floating".into(), "Super+V".into());
        keybinds.insert("lock_screen".into(), "Super+L".into());

        Self {
            keymap: KeymapSpec::default(), // ch(fr), caps:escape, 35Hz / 250ms
            mouse_sensitivity: 0.0,
            mouse_accel_profile: PointerAccelProfile::Flat,
            mouse_natural_scroll: false,
            touchpad_enabled: true,
            touchpad_tap_to_click: true,
            touchpad_natural_scroll: true,
            touchpad_disable_while_typing: true,
            touchpad_speed: 0.2,
            focus_follows_mouse: true,
            keybinds,
        }
    }
}

impl InputSettings {
    pub fn sanitize(&mut self) {
        if self.keymap.layout.trim().is_empty() {
            self.keymap.layout = "ch".to_string();
            self.keymap.variant = "fr".to_string();
        }
        self.keymap.repeat_rate = self.keymap.repeat_rate.clamp(10, 120);
        self.keymap.repeat_delay_ms = self.keymap.repeat_delay_ms.clamp(100, 1000);
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(-1.0, 1.0);
        self.touchpad_speed = self.touchpad_speed.clamp(-1.0, 1.0);
    }

    pub fn apply_preset(&mut self, layout: &str, variant: &str) {
        self.keymap.layout = layout.to_string();
        self.keymap.variant = variant.to_string();
        self.sanitize();
    }

    pub fn known_keymap_presets() -> Vec<KeymapPreset> {
        vec![
            KeymapPreset {
                id: "ch-fr".into(),
                label: "Swiss French (ch / fr)".into(),
                layout: "ch".into(),
                variant: "fr".into(),
            },
            KeymapPreset {
                id: "ch-de".into(),
                label: "Swiss German (ch / de)".into(),
                layout: "ch".into(),
                variant: "de".into(),
            },
            KeymapPreset {
                id: "us".into(),
                label: "English US (us)".into(),
                layout: "us".into(),
                variant: String::new(),
            },
            KeymapPreset {
                id: "us-intl".into(),
                label: "English US International (us / intl)".into(),
                layout: "us".into(),
                variant: "intl".into(),
            },
            KeymapPreset {
                id: "fr".into(),
                label: "French AZERTY (fr)".into(),
                layout: "fr".into(),
                variant: String::new(),
            },
            KeymapPreset {
                id: "de".into(),
                label: "German QWERTZ (de)".into(),
                layout: "de".into(),
                variant: String::new(),
            },
        ]
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert("keymap_layout".into(), SettingValue::Text(self.keymap.layout.clone()));
        m.insert("keymap_variant".into(), SettingValue::Text(self.keymap.variant.clone()));
        m.insert(
            "keymap_options".into(),
            SettingValue::StringList(self.keymap.options.clone()),
        );
        m.insert(
            "repeat_rate".into(),
            SettingValue::Int(self.keymap.repeat_rate as i64),
        );
        m.insert(
            "repeat_delay_ms".into(),
            SettingValue::Int(self.keymap.repeat_delay_ms as i64),
        );
        m.insert(
            "mouse_sensitivity".into(),
            SettingValue::Float(self.mouse_sensitivity as f64),
        );
        m.insert(
            "mouse_accel_profile".into(),
            SettingValue::Text(self.mouse_accel_profile.as_str().into()),
        );
        m.insert(
            "touchpad_tap_to_click".into(),
            SettingValue::Bool(self.touchpad_tap_to_click),
        );
        m.insert(
            "touchpad_natural_scroll".into(),
            SettingValue::Bool(self.touchpad_natural_scroll),
        );
        m.insert(
            "focus_follows_mouse".into(),
            SettingValue::Bool(self.focus_follows_mouse),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("keymap_layout", SettingValue::Text(s)) => self.keymap.layout = s.clone(),
                ("keymap_variant", SettingValue::Text(s)) => self.keymap.variant = s.clone(),
                ("keymap_options", SettingValue::StringList(opts)) => {
                    self.keymap.options = opts.clone();
                }
                ("repeat_rate", SettingValue::Int(n)) => {
                    self.keymap.repeat_rate = (*n).clamp(10, 120) as u16;
                }
                ("repeat_delay_ms", SettingValue::Int(n)) => {
                    self.keymap.repeat_delay_ms = (*n).clamp(100, 1000) as u16;
                }
                ("mouse_sensitivity", SettingValue::Float(f)) => {
                    self.mouse_sensitivity = *f as f32;
                }
                ("mouse_accel_profile", SettingValue::Text(s)) => {
                    self.mouse_accel_profile = PointerAccelProfile::from_str_lossy(s);
                }
                ("touchpad_tap_to_click", SettingValue::Bool(b)) => {
                    self.touchpad_tap_to_click = *b;
                }
                ("touchpad_natural_scroll", SettingValue::Bool(b)) => {
                    self.touchpad_natural_scroll = *b;
                }
                ("focus_follows_mouse", SettingValue::Bool(b)) => {
                    self.focus_follows_mouse = *b;
                }
                _ => {}
            }
        }
        self.sanitize();
    }
}
