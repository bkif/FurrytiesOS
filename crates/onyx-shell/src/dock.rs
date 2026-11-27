//! `56px` bottom floating Liquid Glass Dock with parabolic hover magnification
//! up to `1.45x`, pinned launchers, and running-window indicators.

use onyx_ui::physics::{Spring1D, SpringConfig};

pub const DOCK_HEIGHT_PX: f32 = 56.0;
pub const MAX_MAGNIFICATION: f32 = 1.45;

/// A single pinned or running application item in the dock.
#[derive(Debug, Clone)]
pub struct DockItem {
    pub app_id: String,
    pub label: String,
    pub exec: String,
    pub running: bool,
    pub scale: Spring1D,
}

impl DockItem {
    pub fn new(app_id: &str, label: &str, exec: &str) -> Self {
        Self {
            app_id: app_id.into(),
            label: label.into(),
            exec: exec.into(),
            running: false,
            scale: Spring1D::new(1.0, SpringConfig::SNAPPY),
        }
    }
}

/// Manages dock items and parabolic hover magnification.
pub struct Dock {
    pub items: Vec<DockItem>,
}

impl Dock {
    pub fn new() -> Self {
        Self {
            items: vec![
                DockItem::new("onyx-term", "Terminal", "onyx-term"),
                DockItem::new("onyx-files", "Files", "onyx-files"),
                DockItem::new("onyx-monitor", "Monitor", "onyx-monitor"),
                DockItem::new("firefox", "Browser", "firefox"),
                DockItem::new("code", "VS Code", "code"),
                DockItem::new("steam", "Steam", "steam"),
            ],
        }
    }

    /// Updates target scales using a smooth parabolic falloff centered at `hovered_index`.
    pub fn set_hover(&mut self, hovered_index: Option<usize>) {
        for (i, item) in self.items.iter_mut().enumerate() {
            let target = match hovered_index {
                Some(h) => {
                    let dist = (i as f32 - h as f32).abs();
                    if dist >= 2.2 {
                        1.0
                    } else {
                        let norm = 1.0 - (dist / 2.2);
                        1.0 + (MAX_MAGNIFICATION - 1.0) * norm * norm
                    }
                }
                None => 1.0,
            };
            item.scale.set_target(target);
        }
    }

    pub fn step(&mut self, dt: f32) {
        for item in &mut self.items {
            item.scale.step(dt);
        }
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parabolic_hover_magnifies_center_to_1_45x() {
        let mut dock = Dock::new();
        dock.set_hover(Some(2));
        for _ in 0..120 {
            dock.step(1.0 / 60.0);
        }
        assert!((dock.items[2].scale.value - MAX_MAGNIFICATION).abs() < 0.02);
        assert!(dock.items[1].scale.value > 1.0 && dock.items[1].scale.value < MAX_MAGNIFICATION);
    }
}
