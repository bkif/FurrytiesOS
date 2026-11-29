//! `wlr_layer_shell_v1` surface registry for Top Bar, Dock, Control Center,
//! Launcher, Notifications, and Lockscreen.

use furryties_ui::math::Rect;

/// Layer-shell Z-ordering plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerPlane {
    Background,
    Bottom,
    Top,
    Overlay,
}

/// Anchored layer-shell surface with optional exclusive zone reservation.
#[derive(Debug, Clone)]
pub struct LayerSurface {
    pub id: u64,
    pub namespace: String,
    pub plane: LayerPlane,
    pub exclusive_zone: u32,
    pub anchor_top: bool,
    pub anchor_bottom: bool,
    pub rect: Rect,
}

/// Computes the usable tiling work area after subtracting exclusive zones
/// reserved by Top Bar and Dock layer surfaces.
pub fn compute_work_area(output_w: f32, output_h: f32, layers: &[LayerSurface]) -> Rect {
    let mut top_inset = 0.0f32;
    let mut bottom_inset = 0.0f32;
    for l in layers {
        if l.exclusive_zone == 0 {
            continue;
        }
        if l.anchor_top && !l.anchor_bottom {
            top_inset = top_inset.max(l.exclusive_zone as f32);
        } else if l.anchor_bottom && !l.anchor_top {
            bottom_inset = bottom_inset.max(l.exclusive_zone as f32);
        }
    }
    Rect::new(
        0.0,
        top_inset,
        output_w,
        (output_h - top_inset - bottom_inset).max(1.0),
    )
}
