//! Persistent mutable Binary Space Partitioning (BSP) tiling tree.
//!
//! Supports golden/automatic aspect-ratio splitting, preselection override,
//! interactive split-ratio resizing, directional neighbor lookup & window
//! swapping, subtree rotation, and recursive tree equalization.

use furryties_ipc::protocol::Direction;
use furryties_ui::math::Rect;
use std::collections::HashMap;

/// Split axis of an internal BSP node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    /// Divides space into left (`first`) and right (`second`) panes.
    Vertical,
    /// Divides space into top (`first`) and bottom (`second`) panes.
    Horizontal,
}

impl SplitAxis {
    pub const fn toggled(self) -> Self {
        match self {
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::Vertical,
        }
    }
}

/// Node in a persistent workspace BSP tree.
#[derive(Debug, Clone)]
pub enum BspNode {
    Leaf {
        window_id: u64,
    },
    Split {
        axis: SplitAxis,
        /// Fraction allocated to `first` child (`0.15..=0.85`).
        ratio: f32,
        first: Box<BspNode>,
        second: Box<BspNode>,
    },
}

/// Persistent BSP tree managing one workspace's tiled windows.
#[derive(Debug, Clone, Default)]
pub struct BspTree {
    root: Option<BspNode>,
    pub preselect_axis: Option<SplitAxis>,
    pub default_ratio: f32,
}

impl BspTree {
    pub fn new() -> Self {
        Self {
            root: None,
            preselect_axis: None,
            default_ratio: 0.5,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn window_count(&self) -> usize {
        self.root.as_ref().map(Self::count_node).unwrap_or(0)
    }

    fn count_node(node: &BspNode) -> usize {
        match node {
            BspNode::Leaf { .. } => 1,
            BspNode::Split { first, second, .. } => {
                Self::count_node(first) + Self::count_node(second)
            }
        }
    }

    /// Inserts `window_id` by splitting `anchor_id` (or the rightmost leaf if `None`),
    /// selecting the split axis automatically from the anchor's aspect ratio unless
    /// `preselect_axis` is set.
    pub fn insert(&mut self, window_id: u64, anchor_id: Option<u64>, work_area: Rect) {
        if self.contains(window_id) {
            return;
        }
        let ratio = self.default_ratio.clamp(0.2, 0.8);
        let preselect = self.preselect_axis.take();

        let Some(root) = self.root.take() else {
            self.root = Some(BspNode::Leaf { window_id });
            return;
        };

        let rects = Self::compute_node_rects(&root, work_area, 0.0);
        let target_id = anchor_id.filter(|id| rects.contains_key(id));
        let axis = preselect.unwrap_or_else(|| {
            let r = target_id
                .and_then(|id| rects.get(&id).copied())
                .unwrap_or(work_area);
            if r.width >= r.height {
                SplitAxis::Vertical
            } else {
                SplitAxis::Horizontal
            }
        });

        let (updated, inserted) = Self::insert_into(root, target_id, window_id, axis, ratio);
        self.root = Some(if inserted {
            updated
        } else {
            BspNode::Split {
                axis,
                ratio,
                first: Box::new(updated),
                second: Box::new(BspNode::Leaf { window_id }),
            }
        });
    }

    fn insert_into(
        node: BspNode,
        anchor: Option<u64>,
        new_id: u64,
        axis: SplitAxis,
        ratio: f32,
    ) -> (BspNode, bool) {
        match node {
            BspNode::Leaf { window_id } => {
                if anchor.is_none() || anchor == Some(window_id) {
                    (
                        BspNode::Split {
                            axis,
                            ratio,
                            first: Box::new(BspNode::Leaf { window_id }),
                            second: Box::new(BspNode::Leaf { window_id: new_id }),
                        },
                        true,
                    )
                } else {
                    (BspNode::Leaf { window_id }, false)
                }
            }
            BspNode::Split {
                axis: cur_axis,
                ratio: cur_ratio,
                first,
                second,
            } => {
                if anchor.is_none() {
                    let (new_second, ok) = Self::insert_into(*second, None, new_id, axis, ratio);
                    return (
                        BspNode::Split {
                            axis: cur_axis,
                            ratio: cur_ratio,
                            first,
                            second: Box::new(new_second),
                        },
                        ok,
                    );
                }
                let (new_first, ok) = Self::insert_into(*first, anchor, new_id, axis, ratio);
                if ok {
                    return (
                        BspNode::Split {
                            axis: cur_axis,
                            ratio: cur_ratio,
                            first: Box::new(new_first),
                            second,
                        },
                        true,
                    );
                }
                let (new_second, ok2) = Self::insert_into(*second, anchor, new_id, axis, ratio);
                (
                    BspNode::Split {
                        axis: cur_axis,
                        ratio: cur_ratio,
                        first: Box::new(new_first),
                        second: Box::new(new_second),
                    },
                    ok2,
                )
            }
        }
    }

    /// Removes `window_id` from the BSP tree and promotes its sibling cleanly.
    pub fn remove(&mut self, window_id: u64) -> bool {
        let Some(root) = self.root.take() else {
            return false;
        };
        let (next, removed) = Self::remove_node(root, window_id);
        self.root = next;
        removed
    }

    fn remove_node(node: BspNode, target: u64) -> (Option<BspNode>, bool) {
        match node {
            BspNode::Leaf { window_id } => {
                if window_id == target {
                    (None, true)
                } else {
                    (Some(BspNode::Leaf { window_id }), false)
                }
            }
            BspNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let (f_opt, f_rem) = Self::remove_node(*first, target);
                if f_rem {
                    return match f_opt {
                        Some(f_new) => (
                            Some(BspNode::Split {
                                axis,
                                ratio,
                                first: Box::new(f_new),
                                second,
                            }),
                            true,
                        ),
                        None => (Some(*second), true),
                    };
                }
                let (s_opt, s_rem) = Self::remove_node(*second, target);
                if s_rem {
                    return match s_opt {
                        Some(s_new) => (
                            Some(BspNode::Split {
                                axis,
                                ratio,
                                first: Box::new(f_opt.unwrap()),
                                second: Box::new(s_new),
                            }),
                            true,
                        ),
                        None => (f_opt, true),
                    };
                }
                (
                    Some(BspNode::Split {
                        axis,
                        ratio,
                        first: Box::new(f_opt.unwrap()),
                        second: Box::new(s_opt.unwrap()),
                    }),
                    false,
                )
            }
        }
    }

    pub fn contains(&self, window_id: u64) -> bool {
        fn walk(node: &BspNode, target: u64) -> bool {
            match node {
                BspNode::Leaf { window_id } => *window_id == target,
                BspNode::Split { first, second, .. } => walk(first, target) || walk(second, target),
            }
        }
        self.root.as_ref().is_some_and(|r| walk(r, window_id))
    }

    /// Adjusts the enclosing split ratio for `window_id` along `axis` by `delta`.
    pub fn resize_window(&mut self, window_id: u64, axis: SplitAxis, delta: f32) -> bool {
        fn walk(node: &mut BspNode, target: u64, axis: SplitAxis, delta: f32) -> bool {
            match node {
                BspNode::Leaf { .. } => false,
                BspNode::Split {
                    axis: node_axis,
                    ratio,
                    first,
                    second,
                } => {
                    if walk(first, target, axis, delta) || walk(second, target, axis, delta) {
                        return true;
                    }
                    if *node_axis == axis {
                        let in_first = contains_node(first, target);
                        let in_second = contains_node(second, target);
                        if in_first {
                            *ratio = (*ratio + delta).clamp(0.15, 0.85);
                            return true;
                        } else if in_second {
                            *ratio = (*ratio - delta).clamp(0.15, 0.85);
                            return true;
                        }
                    }
                    false
                }
            }
        }
        self.root
            .as_mut()
            .is_some_and(|r| walk(r, window_id, axis, delta))
    }

    /// Swaps two leaf window IDs in-place preserving the tree geometry.
    pub fn swap_windows(&mut self, a: u64, b: u64) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        fn walk(node: &mut BspNode, a: u64, b: u64) {
            match node {
                BspNode::Leaf { window_id } => {
                    if *window_id == a {
                        *window_id = b;
                    } else if *window_id == b {
                        *window_id = a;
                    }
                }
                BspNode::Split { first, second, .. } => {
                    walk(first, a, b);
                    walk(second, a, b);
                }
            }
        }
        if let Some(root) = self.root.as_mut() {
            walk(root, a, b);
            true
        } else {
            false
        }
    }

    /// Toggles the split axis of the immediate parent split containing `window_id`.
    pub fn rotate_parent(&mut self, window_id: u64) -> bool {
        fn walk(node: &mut BspNode, target: u64) -> bool {
            match node {
                BspNode::Leaf { .. } => false,
                BspNode::Split {
                    axis,
                    first,
                    second,
                    ..
                } => {
                    if matches!(first.as_ref(), BspNode::Leaf { window_id: id } if *id == target)
                        || matches!(second.as_ref(), BspNode::Leaf { window_id: id } if *id == target)
                    {
                        *axis = axis.toggled();
                        return true;
                    }
                    walk(first, target) || walk(second, target)
                }
            }
        }
        self.root.as_mut().is_some_and(|r| walk(r, window_id))
    }

    /// Resets every split ratio across the tree back to `0.5` (balanced proportions).
    pub fn equalize(&mut self) {
        fn walk(node: &mut BspNode) {
            if let BspNode::Split {
                ratio,
                first,
                second,
                ..
            } = node
            {
                *ratio = 0.5;
                walk(first);
                walk(second);
            }
        }
        if let Some(r) = self.root.as_mut() {
            walk(r);
        }
    }

    /// Computes exact tiled rectangles for every leaf window inside `work_area`.
    pub fn layout(&self, work_area: Rect, gap: f32) -> HashMap<u64, Rect> {
        let Some(root) = self.root.as_ref() else {
            return HashMap::new();
        };
        let area = work_area.inset(gap);
        Self::compute_node_rects(root, area, gap)
    }

    fn compute_node_rects(node: &BspNode, area: Rect, gap: f32) -> HashMap<u64, Rect> {
        let mut out = HashMap::new();
        Self::layout_rec(node, area, gap, &mut out);
        out
    }

    fn layout_rec(node: &BspNode, area: Rect, gap: f32, out: &mut HashMap<u64, Rect>) {
        match node {
            BspNode::Leaf { window_id } => {
                out.insert(*window_id, area);
            }
            BspNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let r = ratio.clamp(0.15, 0.85);
                match axis {
                    SplitAxis::Vertical => {
                        let w1 = ((area.width - gap) * r).max(1.0);
                        let w2 = (area.width - gap - w1).max(1.0);
                        let r1 = Rect::new(area.x, area.y, w1, area.height);
                        let r2 = Rect::new(area.x + w1 + gap, area.y, w2, area.height);
                        Self::layout_rec(first, r1, gap, out);
                        Self::layout_rec(second, r2, gap, out);
                    }
                    SplitAxis::Horizontal => {
                        let h1 = ((area.height - gap) * r).max(1.0);
                        let h2 = (area.height - gap - h1).max(1.0);
                        let r1 = Rect::new(area.x, area.y, area.width, h1);
                        let r2 = Rect::new(area.x, area.y + h1 + gap, area.width, h2);
                        Self::layout_rec(first, r1, gap, out);
                        Self::layout_rec(second, r2, gap, out);
                    }
                }
            }
        }
    }

    /// Finds the nearest tiled neighbor window in `direction` from `from_id`.
    pub fn find_neighbor(
        &self,
        from_id: u64,
        direction: Direction,
        work_area: Rect,
        gap: f32,
    ) -> Option<u64> {
        let rects = self.layout(work_area, gap);
        let src = rects.get(&from_id)?;
        let sc = src.center();

        let mut best: Option<(u64, f32)> = None;
        for (&cand_id, cand) in &rects {
            if cand_id == from_id {
                continue;
            }
            let cc = cand.center();
            let dx = cc.x - sc.x;
            let dy = cc.y - sc.y;

            let valid = match direction {
                Direction::Left => dx < -1.0,
                Direction::Right => dx > 1.0,
                Direction::Up => dy < -1.0,
                Direction::Down => dy > 1.0,
            };
            if !valid {
                continue;
            }

            // Favor alignment on the primary axis while penalizing perpendicular drift.
            let score = match direction {
                Direction::Left | Direction::Right => dx.abs() + dy.abs() * 2.2,
                Direction::Up | Direction::Down => dy.abs() + dx.abs() * 2.2,
            };
            if best.is_none_or(|(_, s)| score < s) {
                best = Some((cand_id, score));
            }
        }
        best.map(|(id, _)| id)
    }
}

fn contains_node(node: &BspNode, target: u64) -> bool {
    match node {
        BspNode::Leaf { window_id } => *window_id == target,
        BspNode::Split { first, second, .. } => {
            contains_node(first, target) || contains_node(second, target)
        }
    }
}
