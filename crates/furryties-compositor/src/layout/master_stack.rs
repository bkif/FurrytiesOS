//! Configurable Master-Stack and Monocle workspace tiling engines.
//!
//! Supports arbitrary `master_count`, four master orientations (`Left`, `Right`,
//! `Top`, `Bottom`), dynamic `mfact` ratio adjustment, master promotion, and
//! zero-distraction Monocle full-work-area stacking.

use furryties_ui::math::Rect;
use std::collections::HashMap;

/// Side of the screen occupied by the master column/row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MasterOrientation {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl MasterOrientation {
    pub const fn cycle(self) -> Self {
        match self {
            Self::Left => Self::Top,
            Self::Top => Self::Right,
            Self::Right => Self::Bottom,
            Self::Bottom => Self::Left,
        }
    }
}

/// Stateful configuration for Master-Stack tiling on a workspace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasterStackConfig {
    pub master_ratio: f32,
    pub master_count: usize,
    pub orientation: MasterOrientation,
}

impl Default for MasterStackConfig {
    fn default() -> Self {
        Self {
            master_ratio: 0.55,
            master_count: 1,
            orientation: MasterOrientation::Left,
        }
    }
}

impl MasterStackConfig {
    pub fn adjust_ratio(&mut self, delta: f32) {
        self.master_ratio = (self.master_ratio + delta).clamp(0.20, 0.85);
    }

    pub fn inc_master_count(&mut self) {
        self.master_count = (self.master_count + 1).min(4);
    }

    pub fn dec_master_count(&mut self) {
        self.master_count = self.master_count.saturating_sub(1).max(1);
    }
}

/// Computes Master-Stack rectangles for `window_ids` within `work_area`.
pub fn layout_master_stack(
    window_ids: &[u64],
    work_area: Rect,
    gap: f32,
    cfg: MasterStackConfig,
) -> HashMap<u64, Rect> {
    let mut out = HashMap::new();
    if window_ids.is_empty() {
        return out;
    }

    let area = work_area.inset(gap);
    let m_count = cfg.master_count.max(1).min(window_ids.len());
    let masters = &window_ids[..m_count];
    let stack = &window_ids[m_count..];

    if stack.is_empty() {
        split_evenly(
            masters,
            area,
            gap,
            matches!(cfg.orientation, MasterOrientation::Left | MasterOrientation::Right),
            &mut out,
        );
        return out;
    }

    let ratio = cfg.master_ratio.clamp(0.20, 0.85);
    let (master_area, stack_area, split_vertical_lanes) = match cfg.orientation {
        MasterOrientation::Left => {
            let mw = ((area.width - gap) * ratio).max(1.0);
            let sw = (area.width - gap - mw).max(1.0);
            (
                Rect::new(area.x, area.y, mw, area.height),
                Rect::new(area.x + mw + gap, area.y, sw, area.height),
                true,
            )
        }
        MasterOrientation::Right => {
            let mw = ((area.width - gap) * ratio).max(1.0);
            let sw = (area.width - gap - mw).max(1.0);
            (
                Rect::new(area.x + sw + gap, area.y, mw, area.height),
                Rect::new(area.x, area.y, sw, area.height),
                true,
            )
        }
        MasterOrientation::Top => {
            let mh = ((area.height - gap) * ratio).max(1.0);
            let sh = (area.height - gap - mh).max(1.0);
            (
                Rect::new(area.x, area.y, area.width, mh),
                Rect::new(area.x, area.y + mh + gap, area.width, sh),
                false,
            )
        }
        MasterOrientation::Bottom => {
            let mh = ((area.height - gap) * ratio).max(1.0);
            let sh = (area.height - gap - mh).max(1.0);
            (
                Rect::new(area.x, area.y + sh + gap, area.width, mh),
                Rect::new(area.x, area.y, area.width, sh),
                false,
            )
        }
    };

    split_evenly(masters, master_area, gap, split_vertical_lanes, &mut out);
    split_evenly(stack, stack_area, gap, split_vertical_lanes, &mut out);
    out
}

/// Computes Monocle layout where every tiled window fills the entire inset work area
/// (focused window rendered on top).
pub fn layout_monocle(window_ids: &[u64], work_area: Rect, gap: f32) -> HashMap<u64, Rect> {
    let area = work_area.inset(gap);
    window_ids.iter().map(|&id| (id, area)).collect()
}

fn split_evenly(
    ids: &[u64],
    area: Rect,
    gap: f32,
    stack_vertically: bool,
    out: &mut HashMap<u64, Rect>,
) {
    let n = ids.len();
    if n == 0 {
        return;
    }
    let total_gap = gap * (n.saturating_sub(1) as f32);
    if stack_vertically {
        let h = ((area.height - total_gap) / n as f32).max(1.0);
        for (i, &id) in ids.iter().enumerate() {
            out.insert(id, Rect::new(area.x, area.y + i as f32 * (h + gap), area.width, h));
        }
    } else {
        let w = ((area.width - total_gap) / n as f32).max(1.0);
        for (i, &id) in ids.iter().enumerate() {
            out.insert(id, Rect::new(area.x + i as f32 * (w + gap), area.y, w, area.height));
        }
    }
}
