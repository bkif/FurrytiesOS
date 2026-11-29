//! `56px` bottom floating Liquid Glass Dock combining pinned launchers, running
//! window indicators, continuous parabolic magnification up to `1.45x`, and
//! intelligent auto-hide spring animation.

pub mod apps;
pub mod magnify;
pub mod running_windows;

use crate::dock::apps::{default_pinned_apps, reorder_entries, DockAppEntry};
use crate::dock::magnify::{IconMotion, MagnificationEngine};
use crate::dock::running_windows::{next_focus_target, sync_running_windows};
use furryties_ipc::types::{ThemeTokens, WorkspaceSnapshot};
use furryties_ui::layout::{AlignItems, Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};

pub const DOCK_HEIGHT_PX: f32 = 56.0;
pub const MAX_MAGNIFICATION: f32 = magnify::MAX_MAGNIFICATION;

/// Auto-hide policy for the bottom floating dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockHideMode {
    AlwaysVisible,
    AutoHide,
    IntelligentHide,
}

/// Action resulting from interacting with a dock item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockClickOutcome {
    Launch(Vec<String>),
    FocusWindow(u64),
}

/// Complete Liquid Glass Dock controller.
#[derive(Debug)]
pub struct Dock {
    pub items: Vec<DockAppEntry>,
    pub magnify: MagnificationEngine,
    pub hide_mode: DockHideMode,
    pub visibility: Spring1D,
    pub hovered_slot: Option<f32>,
    pub rendered_width: f32,
}

impl Dock {
    pub fn new() -> Self {
        Self {
            items: default_pinned_apps(),
            magnify: MagnificationEngine::new(),
            hide_mode: DockHideMode::IntelligentHide,
            visibility: Spring1D::new(1.0, SpringConfig::FLUID),
            hovered_slot: None,
            rendered_width: 360.0,
        }
    }

    /// Updates magnification targets for a discrete hovered item index.
    pub fn set_hover(&mut self, hovered_index: Option<usize>) {
        self.hovered_slot = hovered_index.map(|i| i as f32);
        let mut motions: Vec<IconMotion> = self.items.iter().map(|i| i.motion.clone()).collect();
        self.magnify.apply_hover(&mut motions, self.hovered_slot);
        for (item, m) in self.items.iter_mut().zip(motions) {
            item.motion = m;
        }
    }

    /// Updates magnification continuously from pointer coordinates `(x, y)` on a viewport.
    pub fn on_pointer_move(&mut self, pointer_x: f32, pointer_y: f32, viewport_h: f32) {
        let near_bottom = pointer_y >= viewport_h - (DOCK_HEIGHT_PX + 28.0);
        if !near_bottom {
            self.set_hover(None);
            if self.hide_mode == DockHideMode::AutoHide {
                self.visibility.set_target(0.0);
            }
            return;
        }
        self.visibility.set_target(1.0);
        let motions: Vec<IconMotion> = self.items.iter().map(|i| i.motion.clone()).collect();
        let slot = self.magnify.pointer_to_slot(&motions, pointer_x);
        self.hovered_slot = slot;
        let mut updated = motions;
        self.magnify.apply_hover(&mut updated, slot);
        for (item, m) in self.items.iter_mut().zip(updated) {
            item.motion = m;
        }
    }

    /// Synchronizes running windows and updates intelligent auto-hide if a window is fullscreen.
    pub fn sync_workspaces(&mut self, workspaces: &[WorkspaceSnapshot]) {
        sync_running_windows(&mut self.items, workspaces);
        if self.hide_mode == DockHideMode::IntelligentHide {
            let active_fullscreen = workspaces
                .iter()
                .filter(|w| w.active)
                .flat_map(|w| w.windows.iter())
                .any(|win| win.fullscreen);
            self.visibility
                .set_target(if active_fullscreen && self.hovered_slot.is_none() {
                    0.0
                } else {
                    1.0
                });
        }
    }

    pub fn pin_app(&mut self, app_id: &str) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.app_id == app_id) {
            item.pinned = true;
            return true;
        }
        false
    }

    pub fn unpin_app(&mut self, app_id: &str) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.app_id == app_id) {
            item.pinned = false;
            self.items.retain(|i| i.pinned || i.is_running());
            return true;
        }
        false
    }

    pub fn reorder(&mut self, from_idx: usize, to_idx: usize) -> bool {
        reorder_entries(&mut self.items, from_idx, to_idx)
    }

    /// Clicks the item at `index`, launching or cycling focus and triggering launch bounce.
    pub fn activate(&mut self, index: usize, focused_window: Option<u64>) -> Option<DockClickOutcome> {
        let item = self.items.get_mut(index)?;
        if let Some(win_id) = next_focus_target(item, focused_window) {
            Some(DockClickOutcome::FocusWindow(win_id))
        } else {
            item.motion.trigger_launch_bounce();
            Some(DockClickOutcome::Launch(item.launch_argv()))
        }
    }

    /// Steps dock springs and recomputes icon geometry centered at `viewport_w / 2.0`.
    pub fn step(&mut self, dt: f32) {
        self.step_for_viewport(1920.0, dt);
    }

    pub fn step_for_viewport(&mut self, viewport_w: f32, dt: f32) {
        self.visibility.step(dt);
        let mut motions: Vec<IconMotion> = self.items.iter().map(|i| i.motion.clone()).collect();
        self.rendered_width = self
            .magnify
            .step_and_reflow(&mut motions, viewport_w * 0.5, dt);
        for (item, m) in self.items.iter_mut().zip(motions) {
            item.motion = m;
        }
    }

    pub fn build_tree(&self, theme: &ThemeTokens) -> Widget {
        let _ = ColorRGBA::from_hex(&theme.primary, 1.0);
        let mut children = Vec::with_capacity(self.items.len());
        for (idx, item) in self.items.iter().enumerate() {
            let indicator = if item.focused {
                "●"
            } else if item.is_running() {
                "•"
            } else {
                ""
            };
            let label = if item.badge_count > 0 {
                format!("{}{}({})", item.label, indicator, item.badge_count)
            } else {
                format!("{}{}", item.label, indicator)
            };
            children.push(
                Widget::new(
                    300 + idx as u64,
                    WidgetKind::Button {
                        label,
                        action_id: format!("dock:activate:{idx}"),
                        radii: CornerRadii::uniform(12.0),
                    },
                )
                .with_style(LayoutStyle {
                    width: Some(item.motion.computed_size),
                    height: Some(item.motion.computed_size),
                    ..Default::default()
                }),
            );
        }

        Widget::new(
            300,
            WidgetKind::GlassPanel {
                radii: CornerRadii::uniform(20.0),
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::symmetric(12.0, 7.0),
            gap: self.magnify.gap_px,
            align_items: AlignItems::Center,
            height: Some(DOCK_HEIGHT_PX),
            ..Default::default()
        })
        .with_children(children)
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
        assert!((dock.items[2].motion.scale.value - MAX_MAGNIFICATION).abs() < 0.02);
        assert!(
            dock.items[1].motion.scale.value > 1.0
                && dock.items[1].motion.scale.value < MAX_MAGNIFICATION
        );
    }
}
