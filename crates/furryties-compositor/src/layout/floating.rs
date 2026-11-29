//! Floating window manager, magnetic edge/window snapping, corner-resize
//! hit-testing, and named dropdown scratchpad overlay stack.

use furryties_ui::math::{Rect, Vec2};
use std::collections::HashMap;

/// Screen snap zone triggered when dragging a floating window near output edges/corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
}

impl SnapZone {
    /// Computes the target snapped rectangle inside `work_area` with `gap` margin.
    pub fn rect_in(self, work_area: Rect, gap: f32) -> Rect {
        let a = work_area.inset(gap);
        let hw = ((a.width - gap) * 0.5).max(1.0);
        let hh = ((a.height - gap) * 0.5).max(1.0);
        match self {
            Self::LeftHalf => Rect::new(a.x, a.y, hw, a.height),
            Self::RightHalf => Rect::new(a.x + hw + gap, a.y, hw, a.height),
            Self::TopHalf => Rect::new(a.x, a.y, a.width, hh),
            Self::BottomHalf => Rect::new(a.x, a.y + hh + gap, a.width, hh),
            Self::TopLeft => Rect::new(a.x, a.y, hw, hh),
            Self::TopRight => Rect::new(a.x + hw + gap, a.y, hw, hh),
            Self::BottomLeft => Rect::new(a.x, a.y + hh + gap, hw, hh),
            Self::BottomRight => Rect::new(a.x + hw + gap, a.y + hh + gap, hw, hh),
            Self::Maximize => a,
        }
    }

    /// Detects whether a pointer drag at `cursor` hits a snap hot-zone along `work_area`.
    pub fn detect(cursor: Vec2, work_area: Rect, threshold: f32) -> Option<Self> {
        let t = threshold.max(8.0);
        let near_l = (cursor.x - work_area.x) <= t;
        let near_r = (work_area.x + work_area.width - cursor.x) <= t;
        let near_t = (cursor.y - work_area.y) <= t;
        let near_b = (work_area.y + work_area.height - cursor.y) <= t;

        match (near_l, near_r, near_t, near_b) {
            (true, false, true, false) => Some(Self::TopLeft),
            (false, true, true, false) => Some(Self::TopRight),
            (true, false, false, true) => Some(Self::BottomLeft),
            (false, true, false, true) => Some(Self::BottomRight),
            (true, false, false, false) => Some(Self::LeftHalf),
            (false, true, false, false) => Some(Self::RightHalf),
            (false, false, true, false) => Some(Self::Maximize),
            (false, false, false, true) => Some(Self::BottomHalf),
            _ => None,
        }
    }
}

/// Interactive resize border handle flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeEdge {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ResizeEdge {
    /// Detects which edges of `rect` the pointer `pos` is grabbing within `margin` px.
    pub fn hit_test(pos: Vec2, rect: Rect, margin: f32) -> Option<Self> {
        let expanded = Rect::new(
            rect.x - margin,
            rect.y - margin,
            rect.width + margin * 2.0,
            rect.height + margin * 2.0,
        );
        if !expanded.contains(pos) {
            return None;
        }
        let edge = Self {
            left: (pos.x - rect.x).abs() <= margin,
            right: (pos.x - (rect.x + rect.width)).abs() <= margin,
            top: (pos.y - rect.y).abs() <= margin,
            bottom: (pos.y - (rect.y + rect.height)).abs() <= margin,
        };
        if edge.left || edge.right || edge.top || edge.bottom {
            Some(edge)
        } else {
            None
        }
    }

    /// Applies pointer drag `(dx, dy)` to `initial` enforcing minimum dimensions `(min_w, min_h)`.
    pub fn apply_delta(self, initial: Rect, dx: f32, dy: f32, min_w: f32, min_h: f32) -> Rect {
        let mut x = initial.x;
        let mut y = initial.y;
        let mut w = initial.width;
        let mut h = initial.height;

        if self.left {
            let max_dx = (initial.width - min_w).max(0.0);
            let clamped = dx.min(max_dx);
            x += clamped;
            w -= clamped;
        }
        if self.right {
            w = (initial.width + dx).max(min_w);
        }
        if self.top {
            let max_dy = (initial.height - min_h).max(0.0);
            let clamped = dy.min(max_dy);
            y += clamped;
            h -= clamped;
        }
        if self.bottom {
            h = (initial.height + dy).max(min_h);
        }

        Rect::new(x, y, w, h)
    }
}

/// Applies magnetic edge attraction to `candidate` against `work_area` borders and peer floating windows.
pub fn magnetic_snap(
    mut candidate: Rect,
    work_area: Rect,
    peers: &[Rect],
    gap: f32,
    snap_distance: f32,
) -> Rect {
    let thresh = snap_distance.max(2.0);
    let inner = work_area.inset(gap);

    if (candidate.x - inner.x).abs() <= thresh {
        candidate.x = inner.x;
    } else if ((candidate.x + candidate.width) - (inner.x + inner.width)).abs() <= thresh {
        candidate.x = inner.x + inner.width - candidate.width;
    }

    if (candidate.y - inner.y).abs() <= thresh {
        candidate.y = inner.y;
    } else if ((candidate.y + candidate.height) - (inner.y + inner.height)).abs() <= thresh {
        candidate.y = inner.y + inner.height - candidate.height;
    }

    for peer in peers {
        // Snap left edge to peer's right edge (+ gap)
        let target_x = peer.x + peer.width + gap;
        if (candidate.x - target_x).abs() <= thresh {
            candidate.x = target_x;
        }
        // Snap right edge to peer's left edge (- gap)
        let target_rx = peer.x - gap - candidate.width;
        if (candidate.x - target_rx).abs() <= thresh {
            candidate.x = target_rx;
        }
        // Snap top edge to peer's bottom edge (+ gap)
        let target_y = peer.y + peer.height + gap;
        if (candidate.y - target_y).abs() <= thresh {
            candidate.y = target_y;
        }
    }

    candidate
}

/// Named scratchpad overlay registry (e.g., `"term"`, `"ai"`, `"music"`).
#[derive(Debug, Default, Clone)]
pub struct ScratchpadRegistry {
    slots: HashMap<String, ScratchpadSlot>,
}

#[derive(Debug, Clone)]
pub struct ScratchpadSlot {
    pub name: String,
    pub window_id: u64,
    pub visible: bool,
    pub width_ratio: f32,
    pub height_ratio: f32,
}

impl ScratchpadRegistry {
    pub fn bind(&mut self, name: impl Into<String>, window_id: u64) {
        let key = name.into();
        self.slots.insert(
            key.clone(),
            ScratchpadSlot {
                name: key,
                window_id,
                visible: true,
                width_ratio: 0.72,
                height_ratio: 0.68,
            },
        );
    }

    pub fn toggle(&mut self, name: &str) -> Option<(u64, bool)> {
        let slot = self.slots.get_mut(name)?;
        slot.visible = !slot.visible;
        Some((slot.window_id, slot.visible))
    }

    pub fn overlay_rect(&self, name: &str, work_area: Rect) -> Option<Rect> {
        let slot = self.slots.get(name)?;
        let w = (work_area.width * slot.width_ratio).clamp(400.0, work_area.width - 32.0);
        let h = (work_area.height * slot.height_ratio).clamp(260.0, work_area.height - 32.0);
        Some(Rect::new(
            work_area.x + (work_area.width - w) * 0.5,
            work_area.y + (work_area.height - h) * 0.42,
            w,
            h,
        ))
    }

    pub fn unbind_window(&mut self, window_id: u64) {
        self.slots.retain(|_, s| s.window_id != window_id);
    }

    pub fn is_scratchpad_hidden(&self, window_id: u64) -> bool {
        self.slots
            .values()
            .any(|s| s.window_id == window_id && !s.visible)
    }
}
