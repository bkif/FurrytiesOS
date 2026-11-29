//! Strongly-typed theme and Liquid Glass uniform types.

pub use crate::types::{LiquidGlassUniforms, ThemeTokens};
use serde::{Deserialize, Serialize};

/// High-level theme preset selectable from `furryties-ctl` or `furryties-shell`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemePreset {
    pub name: String,
    pub seed_hex: String,
    pub dark_mode: bool,
}

impl ThemePreset {
    pub fn builtin_presets() -> Vec<Self> {
        vec![
            Self {
                name: "Obsidian Violet".into(),
                seed_hex: "#6750A4".into(),
                dark_mode: true,
            },
            Self {
                name: "Glacier Cyan".into(),
                seed_hex: "#00B4D8".into(),
                dark_mode: true,
            },
            Self {
                name: "Crimson Forge".into(),
                seed_hex: "#E63946".into(),
                dark_mode: true,
            },
            Self {
                name: "Emerald Alpine".into(),
                seed_hex: "#2A9D8F".into(),
                dark_mode: true,
            },
            Self {
                name: "Crystal Daylight".into(),
                seed_hex: "#3A86FF".into(),
                dark_mode: false,
            },
        ]
    }
}
