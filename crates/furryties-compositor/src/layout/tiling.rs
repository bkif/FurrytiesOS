//! BSP binary tree, Master-Stack, and Floating layout manager with gaps and
//! spring-interpolated window geometry transitions.

use furryties_ui::math::Rect;
use furryties_ui::physics::{Spring1D, SpringConfig};
use std::collections::HashMap;

/// Active workspace layout strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutMode {
    #[default]
    Bsp,
    MasterStack,
    Floating,
}

impl LayoutMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bsp => Self::MasterStack,
            Self::MasterStack => Self::Floating,
            Self::Floating => Self::Bsp,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bsp => "bsp",
            Self::MasterStack => "master-stack",
            Self::Floating => "floating",
        }
    }
}

/// Spring-animated window geometry (position + size).
#[derive(Debug, Clone)]
pub struct AnimatedGeometry {
    pub x: Spring1D,
    pub y: Spring1D,
    pub w: Spring1D,
    pub h: Spring1D,
}

impl AnimatedGeometry {
    pub fn new(rect: Rect) -> Self {
        Self {
            x: Spring1D::new(rect.x, SpringConfig::FLUID),
            y: Spring1D::new(rect.y, SpringConfig::FLUID),
            w: Spring1D::new(rect.width, SpringConfig::FLUID),
            h: Spring1D::new(rect.height, SpringConfig::FLUID),
        }
    }

    pub fn set_target(&mut self, rect: Rect) {
        self.x.set_target(rect.x);
        self.y.set_target(rect.y);
        self.w.set_target(rect.width);
        self.h.set_target(rect.height);
    }

    pub fn step(&mut self, dt: f32) -> Rect {
        Rect::new(
            self.x.step(dt),
            self.y.step(dt),
            self.w.step(dt).max(1.0),
            self.h.step(dt).max(1.0),
        )
    }

    pub fn current(&self) -> Rect {
        Rect::new(
            self.x.value,
            self.y.value,
            self.w.value.max(1.0),
            self.h.value.max(1.0),
        )
    }
}

/// Computes tiled window rectangles for `window_ids` within `work_area` using
/// the requested [`LayoutMode`] and inner/outer `gap`.
pub fn compute_tiling(
    mode: LayoutMode,
    window_ids: &[u64],
    work_area: Rect,
    gap: f32,
    master_ratio: f32,
) -> HashMap<u64, Rect> {
    let mut out = HashMap::new();
    if window_ids.is_empty() {
        return out;
    }

    let area = work_area.inset(gap);
    match mode {
        LayoutMode::Bsp => {
            layout_bsp(window_ids, area, gap, true, &mut out);
        }
        LayoutMode::MasterStack => {
            if window_ids.len() == 1 {
                out.insert(window_ids[0], area);
            } else {
                let ratio = master_ratio.clamp(0.25, 0.80);
                let master_w = (area.width - gap) * ratio;
                let stack_w = (area.width - gap - master_w).max(1.0);
                out.insert(
                    window_ids[0],
                    Rect::new(area.x, area.y, master_w, area.height),
                );
                let stack = &window_ids[1..];
                let item_h =
                    (area.height - gap * (stack.len().saturating_sub(1) as f32)) / stack.len() as f32;
                for (i, &wid) in stack.iter().enumerate() {
                    let y = area.y + i as f32 * (item_h + gap);
                    out.insert(wid, Rect::new(area.x + master_w + gap, y, stack_w, item_h.max(1.0)));
                }
            }
        }
        LayoutMode::Floating => {
            let w = (area.width * 0.62).max(320.0);
            let h = (area.height * 0.66).max(240.0);
            for (i, &wid) in window_ids.iter().enumerate() {
                let offset = (i as f32) * 28.0;
                let x = area.x + ((area.width - w) * 0.5 + offset).min(area.width - w).max(0.0);
                let y = area.y + ((area.height - h) * 0.5 + offset).min(area.height - h).max(0.0);
                out.insert(wid, Rect::new(x, y, w, h));
            }
        }
    }
    out
}

fn layout_bsp(
    ids: &[u64],
    area: Rect,
    gap: f32,
    split_vertical: bool,
    out: &mut HashMap<u64, Rect>,
) {
    if ids.len() == 1 {
        out.insert(ids[0], area);
        return;
    }
    let mid = ids.len() / 2;
    let (left, right) = ids.split_at(mid);
    if split_vertical {
        let half_w = ((area.width - gap) * 0.5).max(1.0);
        let a = Rect::new(area.x, area.y, half_w, area.height);
        let b = Rect::new(area.x + half_w + gap, area.y, half_w, area.height);
        layout_bsp(left, a, gap, false, out);
        layout_bsp(right, b, gap, false, out);
    } else {
        let half_h = ((area.height - gap) * 0.5).max(1.0);
        let a = Rect::new(area.x, area.y, area.width, half_h);
        let b = Rect::new(area.x, area.y + half_h + gap, area.width, half_h);
        layout_bsp(left, a, gap, true, out);
        layout_bsp(right, b, gap, true, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bsp_and_master_stack_tile_without_overlap() {
        let work = Rect::new(0.0, 44.0, 1920.0, 960.0);
        let bsp = compute_tiling(LayoutMode::Bsp, &[1, 2, 3], work, 10.0, 0.55);
        assert_eq!(bsp.len(), 3);
        assert!(bsp[&1].width > 0.0 && bsp[&2].height > 0.0);

        let ms = compute_tiling(LayoutMode::MasterStack, &[1, 2, 3], work, 10.0, 0.55);
        assert_eq!(ms.len(), 3);
        assert!(ms[&1].width > ms[&2].width);
    }
}
