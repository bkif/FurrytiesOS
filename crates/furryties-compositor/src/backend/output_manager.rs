//! Multi-monitor output manager (`wlr-output-management` / DRM KMS topology).
//!
//! Handles logical output arrangement, fractional HiDPI scaling, VRR/Adaptive-Sync
//! policies, DPMS power states, output rotation transforms, and global-to-output
//! pointer coordinate mapping.

use crate::backend::OutputInfo;
use furryties_ui::math::{Rect, Vec2};
use serde::{Deserialize, Serialize};

/// 90-degree / flipped output transform matching Wayland `wl_output::transform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OutputTransform {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
}

/// Variable Refresh Rate (Adaptive-Sync / FreeSync / G-Sync Compatible) policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VrrPolicy {
    Off,
    #[default]
    FullscreenOnly,
    AlwaysOn,
}

/// Display Power Management Signaling state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DpmsState {
    #[default]
    On,
    Standby,
    Off,
}

/// Supported hardware display mode advertised by EDID / DRM connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub preferred: bool,
}

/// Full managed monitor entry in the compositor's global logical space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedOutput {
    pub id: u32,
    pub name: String,
    pub make: String,
    pub model: String,
    pub enabled: bool,
    pub primary: bool,
    pub logical_x: i32,
    pub logical_y: i32,
    pub mode: DisplayMode,
    pub available_modes: Vec<DisplayMode>,
    pub scale: f32,
    pub transform: OutputTransform,
    pub vrr_capable: bool,
    pub vrr_policy: VrrPolicy,
    pub vrr_active: bool,
    pub dpms: DpmsState,
    pub night_light_kelvin: u32,
}

impl ManagedOutput {
    pub fn from_output_info(id: u32, info: &OutputInfo, primary: bool) -> Self {
        let mode = DisplayMode {
            width: info.width,
            height: info.height,
            refresh_mhz: info.refresh_mhz,
            preferred: true,
        };
        Self {
            id,
            name: info.name.clone(),
            make: "Furryties".into(),
            model: "VirtualDisplay".into(),
            enabled: true,
            primary,
            logical_x: 0,
            logical_y: 0,
            mode,
            available_modes: vec![mode],
            scale: info.scale.clamp(0.5, 4.0),
            transform: OutputTransform::Normal,
            vrr_capable: info.refresh_mhz >= 120_000,
            vrr_policy: VrrPolicy::FullscreenOnly,
            vrr_active: false,
            dpms: DpmsState::On,
            night_light_kelvin: 6500,
        }
    }

    /// Logical rectangle in global compositor coordinates accounting for scale & rotation.
    pub fn logical_rect(&self) -> Rect {
        let (pw, ph) = match self.transform {
            OutputTransform::Rotate90 | OutputTransform::Rotate270 => {
                (self.mode.height, self.mode.width)
            }
            _ => (self.mode.width, self.mode.height),
        };
        let s = self.scale.max(0.25);
        Rect::new(
            self.logical_x as f32,
            self.logical_y as f32,
            pw as f32 / s,
            ph as f32 / s,
        )
    }

    pub fn to_output_info(&self) -> OutputInfo {
        let lr = self.logical_rect();
        OutputInfo {
            name: self.name.clone(),
            width: lr.width.round() as u32,
            height: lr.height.round() as u32,
            refresh_mhz: self.mode.refresh_mhz,
            scale: self.scale,
        }
    }
}

/// Multi-monitor topology manager supporting hotplug, auto-layout, VRR gating, and hit-testing.
#[derive(Debug, Default, Clone)]
pub struct OutputManager {
    outputs: Vec<ManagedOutput>,
    next_id: u32,
}

impl OutputManager {
    pub fn new(primary: OutputInfo) -> Self {
        let mut mgr = Self {
            outputs: Vec::new(),
            next_id: 1,
        };
        mgr.add_output(&primary, true);
        mgr
    }

    pub fn add_output(&mut self, info: &OutputInfo, primary: bool) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let mut out = ManagedOutput::from_output_info(id, info, primary);

        // Place new monitor immediately to the right of existing monitors to avoid overlap.
        let right_edge = self
            .outputs
            .iter()
            .filter(|o| o.enabled)
            .map(|o| {
                let r = o.logical_rect();
                (r.x + r.width).round() as i32
            })
            .max()
            .unwrap_or(0);
        out.logical_x = right_edge;
        out.logical_y = 0;

        if primary {
            for existing in &mut self.outputs {
                existing.primary = false;
            }
        }
        self.outputs.push(out);
        id
    }

    pub fn remove_output(&mut self, name: &str) -> bool {
        let before = self.outputs.len();
        self.outputs.retain(|o| o.name != name);
        if self.outputs.len() != before {
            if !self.outputs.iter().any(|o| o.primary) {
                if let Some(first) = self.outputs.first_mut() {
                    first.primary = true;
                }
            }
            return true;
        }
        false
    }

    pub fn outputs(&self) -> &[ManagedOutput] {
        &self.outputs
    }

    pub fn primary(&self) -> Option<&ManagedOutput> {
        self.outputs
            .iter()
            .find(|o| o.enabled && o.primary)
            .or_else(|| self.outputs.iter().find(|o| o.enabled))
    }

    pub fn find_by_name_mut(&mut self, name: &str) -> Option<&mut ManagedOutput> {
        self.outputs.iter_mut().find(|o| o.name == name)
    }

    /// Finds the enabled monitor containing global pointer coordinate `pos`.
    pub fn output_at(&self, pos: Vec2) -> Option<&ManagedOutput> {
        self.outputs
            .iter()
            .find(|o| o.enabled && o.logical_rect().contains(pos))
    }

    /// Computes the bounding box enclosing all enabled monitors.
    pub fn combined_bounds(&self) -> Rect {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for out in self.outputs.iter().filter(|o| o.enabled) {
            let r = out.logical_rect();
            min_x = min_x.min(r.x);
            min_y = min_y.min(r.y);
            max_x = max_x.max(r.x + r.width);
            max_y = max_y.max(r.y + r.height);
        }
        if !min_x.is_finite() {
            return Rect::new(0.0, 0.0, 1920.0, 1080.0);
        }
        Rect::new(min_x, min_y, (max_x - min_x).max(1.0), (max_y - min_y).max(1.0))
    }

    /// Updates VRR active flag on every monitor based on policy and whether a fullscreen window is active.
    pub fn sync_vrr(&mut self, has_fullscreen_client: bool) {
        for out in &mut self.outputs {
            out.vrr_active = out.vrr_capable
                && match out.vrr_policy {
                    VrrPolicy::Off => false,
                    VrrPolicy::FullscreenOnly => has_fullscreen_client,
                    VrrPolicy::AlwaysOn => true,
                };
        }
    }

    /// Updates DPMS power state across all connected displays.
    pub fn set_all_dpms(&mut self, dpms: DpmsState) {
        for out in &mut self.outputs {
            out.dpms = dpms;
        }
    }
}
