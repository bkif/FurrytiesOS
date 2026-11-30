//! Dynamic DRM connector hotplug & multi-monitor layout manager for `furryties-compositor`.
//!
//! Handles connector connect/disconnect/mode-change events (`Virtual-1`, `eDP-1`,
//! `HDMI-A-1`, `DP-1`), parses mode specifications (`WIDTHxHEIGHT@HZ`), computes
//! logical screen coordinates under `Horizontal`, `Vertical`, or `Mirror` layouts,
//! and performs deterministic primary-output failover when an active display unplugs.

use crate::backend::OutputInfo;
use anyhow::Result;
use furryties_ipc::compositor_types::DisplayOutput;
use furryties_ui::math::Rect;
use serde::{Deserialize, Serialize};

/// Multi-monitor spatial arrangement policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MonitorArrangement {
    #[default]
    Horizontal,
    Vertical,
    Mirror,
}

/// Parsed display mode (`width`, `height`, `refresh_mhz`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputModeSpec {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
}

impl OutputModeSpec {
    pub fn refresh_hz(self) -> f32 {
        self.refresh_mhz as f32 / 1000.0
    }

    pub fn pixel_area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// Parses a human-readable mode string such as `"2560x1440@144"`, `"1280x720@59.94"`,
/// or `"1920x1080"` (defaults to `60.0 Hz`).
pub fn parse_mode_spec(spec: &str) -> Result<OutputModeSpec> {
    let trimmed = spec.trim();
    let (res_part, hz_part) = match trimmed.split_once('@') {
        Some((r, h)) => (r.trim(), Some(h.trim())),
        None => (trimmed, None),
    };
    let (w_str, h_str) = res_part
        .split_once('x')
        .or_else(|| res_part.split_once('X'))
        .ok_or_else(|| anyhow::anyhow!("invalid mode `{spec}`: expected WIDTHxHEIGHT[@HZ]"))?;
    let width: u32 = w_str
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid mode width `{w_str}` in `{spec}`"))?;
    let height: u32 = h_str
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid mode height `{h_str}` in `{spec}`"))?;
    if width < 320 || height < 200 || width > 16384 || height > 16384 {
        anyhow::bail!("mode dimensions out of range: {width}x{height}");
    }
    let refresh_mhz = match hz_part {
        Some(h) => {
            let hz: f64 = h
                .trim_end_matches("Hz")
                .trim_end_matches("hz")
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid refresh rate `{h}` in `{spec}`"))?;
            if !(15.0..=1000.0).contains(&hz) {
                anyhow::bail!("refresh rate out of range: {hz} Hz");
            }
            (hz * 1000.0).round() as u32
        }
        None => 60_000,
    };

    Ok(OutputModeSpec {
        width,
        height,
        refresh_mhz,
    })
}

/// Tracked DRM connector & logical output placement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagedOutput {
    pub connector_id: u32,
    pub name: String,
    pub connected: bool,
    pub enabled: bool,
    pub primary: bool,
    pub mode: OutputModeSpec,
    pub available_modes: Vec<OutputModeSpec>,
    pub scale: f32,
    pub logical_x: i32,
    pub logical_y: i32,
}

impl ManagedOutput {
    pub fn logical_width(&self) -> f32 {
        (self.mode.width as f32 / self.scale.max(0.5)).round()
    }

    pub fn logical_height(&self) -> f32 {
        (self.mode.height as f32 / self.scale.max(0.5)).round()
    }

    pub fn logical_rect(&self) -> Rect {
        Rect::new(
            self.logical_x as f32,
            self.logical_y as f32,
            self.logical_width(),
            self.logical_height(),
        )
    }

    pub fn to_output_info(&self) -> OutputInfo {
        OutputInfo {
            name: self.name.clone(),
            width: self.mode.width,
            height: self.mode.height,
            refresh_mhz: self.mode.refresh_mhz,
            scale: self.scale,
        }
    }

    pub fn to_display_output(&self) -> DisplayOutput {
        DisplayOutput {
            name: self.name.clone(),
            width: self.mode.width,
            height: self.mode.height,
            refresh_hz: self.mode.refresh_hz(),
            scale: self.scale,
            focused: self.primary,
        }
    }
}

/// DRM udev / KMS hotplug event processed by [`OutputHotplugManager`].
#[derive(Debug, Clone, PartialEq)]
pub enum HotplugEvent {
    Connected {
        connector_id: u32,
        name: String,
        preferred_mode: OutputModeSpec,
        available_modes: Vec<OutputModeSpec>,
        scale: f32,
    },
    Disconnected {
        name: String,
    },
    ModeChanged {
        name: String,
        mode: OutputModeSpec,
    },
}

/// Multi-monitor hotplug manager maintaining connector state, layout geometry, and primary failover.
#[derive(Debug, Clone)]
pub struct OutputHotplugManager {
    pub arrangement: MonitorArrangement,
    pub outputs: Vec<ManagedOutput>,
}

impl Default for OutputHotplugManager {
    fn default() -> Self {
        Self::new(MonitorArrangement::Horizontal)
    }
}

impl OutputHotplugManager {
    pub fn new(arrangement: MonitorArrangement) -> Self {
        Self {
            arrangement,
            outputs: Vec::new(),
        }
    }

    /// Processes a DRM hotplug event, updates primary selection if required, and recomputes geometry.
    pub fn apply_event(&mut self, event: HotplugEvent) -> bool {
        let mut changed = false;
        match event {
            HotplugEvent::Connected {
                connector_id,
                name,
                preferred_mode,
                available_modes,
                scale,
            } => {
                let clamped_scale = scale.clamp(0.5, 4.0);
                if let Some(existing) = self.outputs.iter_mut().find(|o| o.name == name) {
                    existing.connector_id = connector_id;
                    existing.connected = true;
                    existing.enabled = true;
                    existing.mode = preferred_mode;
                    existing.available_modes = available_modes;
                    existing.scale = clamped_scale;
                } else {
                    let has_primary = self.outputs.iter().any(|o| o.connected && o.primary);
                    self.outputs.push(ManagedOutput {
                        connector_id,
                        name,
                        connected: true,
                        enabled: true,
                        primary: !has_primary,
                        mode: preferred_mode,
                        available_modes,
                        scale: clamped_scale,
                        logical_x: 0,
                        logical_y: 0,
                    });
                }
                changed = true;
            }
            HotplugEvent::Disconnected { name } => {
                if let Some(existing) = self.outputs.iter_mut().find(|o| o.name == name) {
                    if existing.connected {
                        existing.connected = false;
                        existing.enabled = false;
                        existing.primary = false;
                        changed = true;
                    }
                }
            }
            HotplugEvent::ModeChanged { name, mode } => {
                if let Some(existing) = self.outputs.iter_mut().find(|o| o.name == name) {
                    if existing.mode != mode {
                        existing.mode = mode;
                        changed = true;
                    }
                }
            }
        }

        if changed {
            self.ensure_primary_failover();
            self.recompute_layout();
        }
        changed
    }

    /// Switches the multi-monitor arrangement and immediately recalculates logical coordinates.
    pub fn set_arrangement(&mut self, arrangement: MonitorArrangement) {
        self.arrangement = arrangement;
        self.recompute_layout();
    }

    /// Explicitly designates `name` as the primary output if it is currently connected.
    pub fn set_primary(&mut self, name: &str) -> bool {
        if !self
            .outputs
            .iter()
            .any(|o| o.name == name && o.connected && o.enabled)
        {
            return false;
        }
        for o in &mut self.outputs {
            o.primary = o.name == name;
        }
        self.recompute_layout();
        true
    }

    /// Returns the currently active primary output, if any connector is attached.
    pub fn primary_output(&self) -> Option<&ManagedOutput> {
        self.outputs
            .iter()
            .find(|o| o.connected && o.enabled && o.primary)
            .or_else(|| self.outputs.iter().find(|o| o.connected && o.enabled))
    }

    /// Returns all currently connected and enabled outputs.
    pub fn active_outputs(&self) -> Vec<&ManagedOutput> {
        self.outputs
            .iter()
            .filter(|o| o.connected && o.enabled)
            .collect()
    }

    /// Computes the bounding desktop canvas spanning every enabled output.
    pub fn total_logical_bounds(&self) -> Rect {
        let mut max_x = 0.0f32;
        let mut max_y = 0.0f32;
        for out in self.active_outputs() {
            let r = out.logical_rect();
            max_x = max_x.max(r.x + r.width);
            max_y = max_y.max(r.y + r.height);
        }
        Rect::new(0.0, 0.0, max_x, max_y)
    }

    /// Exports connected outputs as IPC [`DisplayOutput`] snapshots.
    pub fn display_snapshots(&self) -> Vec<DisplayOutput> {
        self.active_outputs()
            .into_iter()
            .map(ManagedOutput::to_display_output)
            .collect()
    }

    /// Guarantees that if at least one output is connected, exactly one is marked primary.
    fn ensure_primary_failover(&mut self) {
        if self.outputs.iter().any(|o| o.connected && o.enabled && o.primary) {
            return;
        }
        let best_idx = self
            .outputs
            .iter()
            .enumerate()
            .filter(|(_, o)| o.connected && o.enabled)
            .max_by(|(_, a), (_, b)| {
                let a_internal = a.name.starts_with("eDP") || a.name.starts_with("Virtual");
                let b_internal = b.name.starts_with("eDP") || b.name.starts_with("Virtual");
                a_internal
                    .cmp(&b_internal)
                    .then_with(|| a.mode.pixel_area().cmp(&b.mode.pixel_area()))
            })
            .map(|(i, _)| i);

        for (i, o) in self.outputs.iter_mut().enumerate() {
            o.primary = Some(i) == best_idx;
        }
    }

    /// Recomputes `(logical_x, logical_y)` for all connected outputs placing the primary at `(0, 0)`.
    pub fn recompute_layout(&mut self) {
        let mut order: Vec<usize> = self
            .outputs
            .iter()
            .enumerate()
            .filter(|(_, o)| o.connected && o.enabled)
            .map(|(i, _)| i)
            .collect();
        order.sort_by_key(|&i| (!self.outputs[i].primary, self.outputs[i].connector_id));

        let mut cursor_x = 0i32;
        let mut cursor_y = 0i32;

        for idx in order {
            let out = &mut self.outputs[idx];
            match self.arrangement {
                MonitorArrangement::Horizontal => {
                    out.logical_x = cursor_x;
                    out.logical_y = 0;
                    cursor_x += out.logical_width() as i32;
                }
                MonitorArrangement::Vertical => {
                    out.logical_x = 0;
                    out.logical_y = cursor_y;
                    cursor_y += out.logical_height() as i32;
                }
                MonitorArrangement::Mirror => {
                    out.logical_x = 0;
                    out.logical_y = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_parser_handles_fractional_hz_and_validation() {
        let m1 = parse_mode_spec("2560x1440@144").unwrap();
        assert_eq!((m1.width, m1.height, m1.refresh_mhz), (2560, 1440, 144_000));

        let m2 = parse_mode_spec("1280x720@59.94Hz").unwrap();
        assert_eq!((m2.width, m2.height, m2.refresh_mhz), (1280, 720, 59_940));

        let m3 = parse_mode_spec("1920x1080").unwrap();
        assert_eq!(m3.refresh_mhz, 60_000);

        assert!(parse_mode_spec("bad-mode").is_err());
        assert!(parse_mode_spec("100x100@60").is_err());
    }

    #[test]
    fn hotplug_layout_and_primary_failover_work() {
        let mut mgr = OutputHotplugManager::new(MonitorArrangement::Horizontal);
        let m_hd = parse_mode_spec("1920x1080@60").unwrap();
        let m_4k = parse_mode_spec("3840x2160@60").unwrap();

        mgr.apply_event(HotplugEvent::Connected {
            connector_id: 1,
            name: "Virtual-1".into(),
            preferred_mode: m_hd,
            available_modes: vec![m_hd],
            scale: 1.0,
        });
        mgr.apply_event(HotplugEvent::Connected {
            connector_id: 2,
            name: "DP-1".into(),
            preferred_mode: m_4k,
            available_modes: vec![m_4k],
            scale: 2.0,
        });

        assert_eq!(mgr.primary_output().unwrap().name, "Virtual-1");
        let dp1 = mgr.outputs.iter().find(|o| o.name == "DP-1").unwrap();
        assert_eq!((dp1.logical_x, dp1.logical_y), (1920, 0));
        assert_eq!(mgr.total_logical_bounds(), Rect::new(0.0, 0.0, 3840.0, 1080.0));

        mgr.set_arrangement(MonitorArrangement::Vertical);
        let dp1_v = mgr.outputs.iter().find(|o| o.name == "DP-1").unwrap();
        assert_eq!((dp1_v.logical_x, dp1_v.logical_y), (0, 1080));

        mgr.apply_event(HotplugEvent::Disconnected {
            name: "Virtual-1".into(),
        });
        assert_eq!(mgr.primary_output().unwrap().name, "DP-1");
        let dp1_after = mgr.outputs.iter().find(|o| o.name == "DP-1").unwrap();
        assert_eq!((dp1_after.logical_x, dp1_after.logical_y), (0, 0));
    }
}
