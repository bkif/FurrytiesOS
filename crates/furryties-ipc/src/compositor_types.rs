//! Strongly-typed compositor workspace, window, and output metadata types.

pub use crate::protocol::CompositorAction;
pub use crate::types::{WindowInfo, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};

/// Output display geometry reported by `furryties-compositor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayOutput {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f32,
    pub scale: f32,
    pub focused: bool,
}
