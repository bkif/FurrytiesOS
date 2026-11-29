//! Structured JSON and compact NDJSON output formatters for scripting `furryties-ctl`.

use anyhow::Result;
use serde::Serialize;

/// Output serialization mode selected via CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputMode {
    #[default]
    Human,
    JsonPretty,
    JsonCompact,
}

impl OutputMode {
    pub fn from_flags(json: bool, compact: bool) -> Self {
        if json && compact {
            Self::JsonCompact
        } else if json {
            Self::JsonPretty
        } else {
            Self::Human
        }
    }

    pub fn is_json(self) -> bool {
        matches!(self, Self::JsonPretty | Self::JsonCompact)
    }
}

/// Serializes any `Serialize` value according to `mode`.
pub fn format_json<T: Serialize>(value: &T, compact: bool) -> Result<String> {
    let out = if compact {
        serde_json::to_string(value)?
    } else {
        serde_json::to_string_pretty(value)?
    };
    Ok(out)
}
