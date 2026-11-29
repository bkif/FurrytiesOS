//! `wlr-layer-shell` surface lifecycle manager for `furryties-shell`.
//!
//! Computes anchored output rectangles, exclusive screen zones, keyboard
//! interactivity levels, Z-layer ordering, and pointer hit-testing across
//! TopBar, Dock, Control Center, Launcher, Notification Toasts/Drawer, OSD,
//! Alt+Tab Switcher, Lockscreen, and Wallpaper surfaces.

use crate::control_center::CONTROL_CENTER_WIDTH_PX;
use crate::dock::DOCK_HEIGHT_PX;
use crate::topbar::TOPBAR_HEIGHT_PX;
use furryties_ui::math::{Rect, Vec2};
use serde::{Deserialize, Serialize};

/// Wayland `zwlr_layer_shell_v1` layer band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ShellLayer {
    Background = 0,
    Bottom = 1,
    Top = 2,
    Overlay = 3,
}

/// Wayland `zwlr_layer_surface_v1` keyboard grab mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyboardMode {
    None,
    OnDemand,
    Exclusive,
}

/// Named desktop shell surface role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceRole {
    Wallpaper,
    TopBar,
    Dock,
    ControlCenter,
    Launcher,
    ToastStack,
    NotificationDrawer,
    Osd,
    WindowSwitcher,
    LockScreen,
}

/// Anchored geometry and protocol attributes for one layer surface.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellSurfaceDescriptor {
    pub role: SurfaceRole,
    pub output_name: String,
    pub layer: ShellLayer,
    pub keyboard: KeyboardMode,
    pub exclusive_zone: i32,
    pub bounds: Rect,
    pub visible: bool,
}

/// Multi-output `wlr-layer-shell` surface layout calculator & hit-tester.
#[derive(Debug, Clone)]
pub struct SurfaceManager {
    pub output_name: String,
    pub output_width: f32,
    pub output_height: f32,
    pub scale_factor: f32,
    pub surfaces: Vec<ShellSurfaceDescriptor>,
}

impl SurfaceManager {
    pub fn new(output_name: impl Into<String>, width: f32, height: f32, scale: f32) -> Self {
        let mut mgr = Self {
            output_name: output_name.into(),
            output_width: width.max(640.0),
            output_height: height.max(480.0),
            scale_factor: scale.clamp(0.5, 4.0),
            surfaces: Vec::new(),
        };
        mgr.rebuild_layout(400.0, false, false, false, false, false, false, false);
        mgr
    }

    pub fn resize_output(&mut self, width: f32, height: f32, scale: f32) {
        self.output_width = width.max(640.0);
        self.output_height = height.max(480.0);
        self.scale_factor = scale.clamp(0.5, 4.0);
    }

    /// Recomputes all shell surface bounds & keyboard grabs from live visibility flags.
    #[allow(clippy::too_many_arguments)]
    pub fn rebuild_layout(
        &mut self,
        dock_width: f32,
        control_center_open: bool,
        launcher_open: bool,
        drawer_open: bool,
        has_toasts: bool,
        osd_visible: bool,
        switcher_open: bool,
        locked: bool,
    ) {
        let w = self.output_width;
        let h = self.output_height;
        let out = self.output_name.clone();
        let dock_w = (dock_width + 28.0).clamp(180.0, w - 48.0);

        self.surfaces = vec![
            ShellSurfaceDescriptor {
                role: SurfaceRole::Wallpaper,
                output_name: out.clone(),
                layer: ShellLayer::Background,
                keyboard: KeyboardMode::None,
                exclusive_zone: -1,
                bounds: Rect::new(0.0, 0.0, w, h),
                visible: true,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::TopBar,
                output_name: out.clone(),
                layer: ShellLayer::Top,
                keyboard: KeyboardMode::None,
                exclusive_zone: (TOPBAR_HEIGHT_PX + 12.0) as i32,
                bounds: Rect::new(12.0, 8.0, (w - 24.0).max(320.0), TOPBAR_HEIGHT_PX),
                visible: !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::Dock,
                output_name: out.clone(),
                layer: ShellLayer::Top,
                keyboard: KeyboardMode::None,
                exclusive_zone: (DOCK_HEIGHT_PX + 14.0) as i32,
                bounds: Rect::new((w - dock_w) * 0.5, h - DOCK_HEIGHT_PX - 10.0, dock_w, DOCK_HEIGHT_PX),
                visible: !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::ToastStack,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::None,
                exclusive_zone: 0,
                bounds: Rect::new((w - 356.0).max(16.0), TOPBAR_HEIGHT_PX + 20.0, 340.0, 340.0),
                visible: has_toasts && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::ControlCenter,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::OnDemand,
                exclusive_zone: 0,
                bounds: Rect::new(
                    (w - CONTROL_CENTER_WIDTH_PX - 12.0).max(12.0),
                    TOPBAR_HEIGHT_PX + 16.0,
                    CONTROL_CENTER_WIDTH_PX,
                    (h - TOPBAR_HEIGHT_PX - 96.0).clamp(320.0, 620.0),
                ),
                visible: control_center_open && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::NotificationDrawer,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::OnDemand,
                exclusive_zone: 0,
                bounds: Rect::new(
                    (w - 376.0).max(12.0),
                    TOPBAR_HEIGHT_PX + 16.0,
                    360.0,
                    (h - TOPBAR_HEIGHT_PX - 96.0).clamp(300.0, 560.0),
                ),
                visible: drawer_open && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::Launcher,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::Exclusive,
                exclusive_zone: 0,
                bounds: Rect::new((w - 620.0) * 0.5, h * 0.18, 620.0, 440.0),
                visible: launcher_open && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::WindowSwitcher,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::Exclusive,
                exclusive_zone: 0,
                bounds: Rect::new((w - 720.0).max(32.0) * 0.5, (h - 160.0) * 0.5, 720.0_f32.min(w - 32.0), 160.0),
                visible: switcher_open && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::Osd,
                output_name: out.clone(),
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::None,
                exclusive_zone: 0,
                bounds: Rect::new((w - 260.0) * 0.5, h - DOCK_HEIGHT_PX - 82.0, 260.0, 46.0),
                visible: osd_visible && !locked,
            },
            ShellSurfaceDescriptor {
                role: SurfaceRole::LockScreen,
                output_name: out,
                layer: ShellLayer::Overlay,
                keyboard: KeyboardMode::Exclusive,
                exclusive_zone: -1,
                bounds: Rect::new(0.0, 0.0, w, h),
                visible: locked,
            },
        ];
    }

    pub fn surface(&self, role: SurfaceRole) -> Option<&ShellSurfaceDescriptor> {
        self.surfaces.iter().find(|s| s.role == role)
    }

    /// Returns the topmost visible surface containing `point` (excluding wallpaper unless nothing else hit).
    pub fn hit_test(&self, point: Vec2) -> Option<SurfaceRole> {
        self.surfaces
            .iter()
            .rev()
            .find(|s| s.visible && s.bounds.contains(point))
            .map(|s| s.role)
    }

    /// Returns the surface currently holding exclusive keyboard focus, if any.
    pub fn exclusive_keyboard_holder(&self) -> Option<SurfaceRole> {
        self.surfaces
            .iter()
            .rev()
            .find(|s| s.visible && s.keyboard == KeyboardMode::Exclusive)
            .map(|s| s.role)
    }

    /// Computes total top & bottom exclusive margins for compositor work-area reservation.
    pub fn reserved_margins(&self) -> (f32, f32) {
        let top = self
            .surface(SurfaceRole::TopBar)
            .filter(|s| s.visible)
            .map(|s| s.exclusive_zone.max(0) as f32)
            .unwrap_or(0.0);
        let bottom = self
            .surface(SurfaceRole::Dock)
            .filter(|s| s.visible)
            .map(|s| s.exclusive_zone.max(0) as f32)
            .unwrap_or(0.0);
        (top, bottom)
    }
}
