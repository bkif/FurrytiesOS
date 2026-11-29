//! Interactive binary split-pane tree supporting recursive splitting, closing,
//! ratio resizing, directional focus navigation, zoom-toggle, and divider bars.

use furryties_ui::math::{Rect, Vec2};

/// Split orientation of a container node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

/// Cardinal focus direction between split panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Divider bar geometry emitted between split panes for Liquid Glass separators.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitDivider {
    pub axis: SplitAxis,
    pub rect: Rect,
}

/// Recursive binary split tree.
#[derive(Debug, Clone)]
pub enum SplitNode {
    Leaf { pane_id: u64 },
    Branch {
        axis: SplitAxis,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    pub fn leaf(pane_id: u64) -> Self {
        Self::Leaf { pane_id }
    }

    pub fn pane_ids(&self, out: &mut Vec<u64>) {
        match self {
            Self::Leaf { pane_id } => out.push(*pane_id),
            Self::Branch { first, second, .. } => {
                first.pane_ids(out);
                second.pane_ids(out);
            }
        }
    }

    pub fn contains_pane(&self, target: u64) -> bool {
        match self {
            Self::Leaf { pane_id } => *pane_id == target,
            Self::Branch { first, second, .. } => {
                first.contains_pane(target) || second.contains_pane(target)
            }
        }
    }

    /// Splits leaf `target_pane` along `axis`, inserting `new_pane` as the second sibling.
    pub fn split_pane(&mut self, target_pane: u64, axis: SplitAxis, new_pane: u64) -> bool {
        match self {
            Self::Leaf { pane_id } if *pane_id == target_pane => {
                let old_id = *pane_id;
                *self = Self::Branch {
                    axis,
                    ratio: 0.5,
                    first: Box::new(Self::Leaf { pane_id: old_id }),
                    second: Box::new(Self::Leaf { pane_id: new_pane }),
                };
                true
            }
            Self::Leaf { .. } => false,
            Self::Branch { first, second, .. } => {
                first.split_pane(target_pane, axis, new_pane)
                    || second.split_pane(target_pane, axis, new_pane)
            }
        }
    }

    /// Removes `target_pane` from the tree, collapsing its parent branch into the surviving sibling.
    /// Returns `None` if `self` itself was the sole leaf matching `target_pane`.
    pub fn remove_pane(self, target_pane: u64) -> Option<Self> {
        match self {
            Self::Leaf { pane_id } => {
                if pane_id == target_pane {
                    None
                } else {
                    Some(Self::Leaf { pane_id })
                }
            }
            Self::Branch {
                axis,
                ratio,
                first,
                second,
            } => {
                if first.contains_pane(target_pane) {
                    match first.remove_pane(target_pane) {
                        Some(f) => Some(Self::Branch {
                            axis,
                            ratio,
                            first: Box::new(f),
                            second,
                        }),
                        None => Some(*second),
                    }
                } else if second.contains_pane(target_pane) {
                    match second.remove_pane(target_pane) {
                        Some(s) => Some(Self::Branch {
                            axis,
                            ratio,
                            first,
                            second: Box::new(s),
                        }),
                        None => Some(*first),
                    }
                } else {
                    Some(Self::Branch {
                        axis,
                        ratio,
                        first,
                        second,
                    })
                }
            }
        }
    }

    /// Adjusts the split ratio of the nearest ancestor branch matching `axis` that contains `target_pane`.
    pub fn adjust_ratio(&mut self, target_pane: u64, axis: SplitAxis, delta: f32) -> bool {
        match self {
            Self::Leaf { .. } => false,
            Self::Branch {
                axis: node_axis,
                ratio,
                first,
                second,
            } => {
                if !first.contains_pane(target_pane) && !second.contains_pane(target_pane) {
                    return false;
                }
                if first.adjust_ratio(target_pane, axis, delta)
                    || second.adjust_ratio(target_pane, axis, delta)
                {
                    return true;
                }
                if *node_axis == axis {
                    let sign = if first.contains_pane(target_pane) {
                        1.0
                    } else {
                        -1.0
                    };
                    *ratio = (*ratio + delta * sign).clamp(0.15, 0.85);
                    return true;
                }
                false
            }
        }
    }

    /// Computes pane rectangles inside `area` without divider gaps.
    pub fn layout(&self, area: Rect, out: &mut Vec<(u64, Rect)>) {
        let mut dividers = Vec::new();
        self.layout_with_dividers(area, 0.0, out, &mut dividers);
    }

    /// Computes pane rectangles and separator bars inside `area` with `divider_px` thickness.
    pub fn layout_with_dividers(
        &self,
        area: Rect,
        divider_px: f32,
        out: &mut Vec<(u64, Rect)>,
        dividers: &mut Vec<SplitDivider>,
    ) {
        match self {
            Self::Leaf { pane_id } => out.push((*pane_id, area)),
            Self::Branch {
                axis,
                ratio,
                first,
                second,
            } => {
                let r = ratio.clamp(0.15, 0.85);
                let gap = divider_px.max(0.0);
                match axis {
                    SplitAxis::Vertical => {
                        let avail_w = (area.width - gap).max(1.0);
                        let w1 = (avail_w * r).round();
                        let w2 = (avail_w - w1).max(1.0);
                        first.layout_with_dividers(
                            Rect::new(area.x, area.y, w1, area.height),
                            gap,
                            out,
                            dividers,
                        );
                        if gap > 0.0 {
                            dividers.push(SplitDivider {
                                axis: SplitAxis::Vertical,
                                rect: Rect::new(area.x + w1, area.y, gap, area.height),
                            });
                        }
                        second.layout_with_dividers(
                            Rect::new(area.x + w1 + gap, area.y, w2, area.height),
                            gap,
                            out,
                            dividers,
                        );
                    }
                    SplitAxis::Horizontal => {
                        let avail_h = (area.height - gap).max(1.0);
                        let h1 = (avail_h * r).round();
                        let h2 = (avail_h - h1).max(1.0);
                        first.layout_with_dividers(
                            Rect::new(area.x, area.y, area.width, h1),
                            gap,
                            out,
                            dividers,
                        );
                        if gap > 0.0 {
                            dividers.push(SplitDivider {
                                axis: SplitAxis::Horizontal,
                                rect: Rect::new(area.x, area.y + h1, area.width, gap),
                            });
                        }
                        second.layout_with_dividers(
                            Rect::new(area.x, area.y + h1 + gap, area.width, h2),
                            gap,
                            out,
                            dividers,
                        );
                    }
                }
            }
        }
    }

    /// Finds the closest neighbor pane in `dir` relative to `focused_pane` within `area`.
    pub fn neighbor(&self, area: Rect, focused_pane: u64, dir: PaneDirection) -> Option<u64> {
        let mut rects = Vec::new();
        self.layout(area, &mut rects);
        let (_, cur) = rects.iter().find(|(id, _)| *id == focused_pane)?;
        let cur_center = Vec2::new(cur.x + cur.width * 0.5, cur.y + cur.height * 0.5);

        rects
            .iter()
            .filter(|(id, _)| *id != focused_pane)
            .filter_map(|(id, r)| {
                let c = Vec2::new(r.x + r.width * 0.5, r.y + r.height * 0.5);
                let dx = c.x - cur_center.x;
                let dy = c.y - cur_center.y;
                let valid = match dir {
                    PaneDirection::Left => dx < -1.0,
                    PaneDirection::Right => dx > 1.0,
                    PaneDirection::Up => dy < -1.0,
                    PaneDirection::Down => dy > 1.0,
                };
                if !valid {
                    return None;
                }
                let primary = match dir {
                    PaneDirection::Left | PaneDirection::Right => dx.abs(),
                    PaneDirection::Up | PaneDirection::Down => dy.abs(),
                };
                let cross = match dir {
                    PaneDirection::Left | PaneDirection::Right => dy.abs(),
                    PaneDirection::Up | PaneDirection::Down => dx.abs(),
                };
                let score = primary + cross * 2.5;
                Some((*id, score))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}
