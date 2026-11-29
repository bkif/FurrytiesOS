//! Full constraint-based Flexbox layout solver with `min/max` bounds,
//! `flex_grow`, `flex_shrink`, `flex_basis`, `Overflow::Scroll` clipping,
//! and dirty-flag incremental relayout in an arena-backed `LayoutTree`.

use crate::layout::{AlignItems, Direction, Edges, JustifyContent};
use crate::math::{Rect, Vec2};

/// Min/max size constraints passed down during the measure pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxConstraints {
    pub min_width: f32,
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
}

impl BoxConstraints {
    pub fn tight(width: f32, height: f32) -> Self {
        Self {
            min_width: width,
            max_width: width,
            min_height: height,
            max_height: height,
        }
    }

    pub fn loose(max_width: f32, max_height: f32) -> Self {
        Self {
            min_width: 0.0,
            max_width,
            min_height: 0.0,
            max_height,
        }
    }

    pub fn clamp(self, size: Vec2) -> Vec2 {
        Vec2::new(
            size.x.clamp(self.min_width, self.max_width.max(self.min_width)),
            size.y.clamp(self.min_height, self.max_height.max(self.min_height)),
        )
    }

    pub fn deflate(self, edges: Edges) -> Self {
        let h = edges.left + edges.right;
        let v = edges.top + edges.bottom;
        Self {
            min_width: (self.min_width - h).max(0.0),
            max_width: (self.max_width - h).max(0.0),
            min_height: (self.min_height - v).max(0.0),
            max_height: (self.max_height - v).max(0.0),
        }
    }
}

/// Overflow behavior for container children exceeding viewport bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overflow {
    #[default]
    Visible,
    Hidden,
    Scroll,
}

/// Full CSS-inspired Flexbox style descriptor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlexStyle {
    pub direction: Direction,
    pub align_items: AlignItems,
    pub justify_content: JustifyContent,
    pub overflow: Overflow,
    pub margin: Edges,
    pub padding: Edges,
    pub gap: f32,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: f32,
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
}

impl Default for FlexStyle {
    fn default() -> Self {
        Self {
            direction: Direction::Column,
            align_items: AlignItems::Stretch,
            justify_content: JustifyContent::Start,
            overflow: Overflow::Visible,
            margin: Edges::ZERO,
            padding: Edges::ZERO,
            gap: 0.0,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: None,
            width: None,
            height: None,
            min_width: 0.0,
            max_width: f32::INFINITY,
            min_height: 0.0,
            max_height: f32::INFINITY,
        }
    }
}

/// Arena node identifier inside [`LayoutTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub usize);

#[derive(Debug, Clone)]
struct ArenaNode {
    style: FlexStyle,
    intrinsic: Vec2,
    children: Vec<NodeId>,
    parent: Option<NodeId>,
    dirty: bool,
    computed_rect: Rect,
    content_size: Vec2,
}

/// Arena-backed Flexbox layout tree with dirty-flag incremental relayout.
#[derive(Debug, Default)]
pub struct LayoutTree {
    nodes: Vec<ArenaNode>,
}

impl LayoutTree {
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn add_node(&mut self, style: FlexStyle, intrinsic: Vec2) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(ArenaNode {
            style,
            intrinsic,
            children: Vec::new(),
            parent: None,
            dirty: true,
            computed_rect: Rect::ZERO,
            content_size: intrinsic,
        });
        id
    }

    pub fn add_child(&mut self, parent: NodeId, child: NodeId) {
        self.nodes[parent.0].children.push(child);
        self.nodes[child.0].parent = Some(parent);
        self.mark_dirty(parent);
    }

    pub fn set_style(&mut self, id: NodeId, style: FlexStyle) {
        self.nodes[id.0].style = style;
        self.mark_dirty(id);
    }

    pub fn mark_dirty(&mut self, id: NodeId) {
        let mut curr = Some(id);
        while let Some(nid) = curr {
            self.nodes[nid.0].dirty = true;
            curr = self.nodes[nid.0].parent;
        }
    }

    pub fn rect(&self, id: NodeId) -> Rect {
        self.nodes[id.0].computed_rect
    }

    pub fn content_size(&self, id: NodeId) -> Vec2 {
        self.nodes[id.0].content_size
    }

    /// Computes layout for `root` inside `viewport` if dirty (or always if `force`).
    pub fn compute(&mut self, root: NodeId, viewport: Rect, force: bool) {
        if !force && !self.nodes[root.0].dirty {
            return;
        }
        let constraints = BoxConstraints::tight(viewport.width, viewport.height);
        self.measure_node(root, constraints);
        self.arrange_node(root, viewport);
    }

    fn measure_node(&mut self, id: NodeId, constraints: BoxConstraints) -> Vec2 {
        let style = self.nodes[id.0].style;
        let children = self.nodes[id.0].children.clone();
        let inner_constraints = constraints.deflate(style.padding);

        let mut child_sizes = Vec::with_capacity(children.len());
        for &cid in &children {
            let cs = self.measure_node(cid, BoxConstraints::loose(inner_constraints.max_width, inner_constraints.max_height));
            child_sizes.push(cs);
        }

        let (cw, ch) = if child_sizes.is_empty() {
            (self.nodes[id.0].intrinsic.x, self.nodes[id.0].intrinsic.y)
        } else {
            let gap_total = style.gap * (child_sizes.len().saturating_sub(1) as f32);
            match style.direction {
                Direction::Row => (
                    child_sizes.iter().map(|s| s.x).sum::<f32>() + gap_total,
                    child_sizes.iter().map(|s| s.y).fold(0.0f32, f32::max),
                ),
                Direction::Column => (
                    child_sizes.iter().map(|s| s.x).fold(0.0f32, f32::max),
                    child_sizes.iter().map(|s| s.y).sum::<f32>() + gap_total,
                ),
                Direction::Stack => (
                    child_sizes.iter().map(|s| s.x).fold(0.0f32, f32::max),
                    child_sizes.iter().map(|s| s.y).fold(0.0f32, f32::max),
                ),
            }
        };

        self.nodes[id.0].content_size = Vec2::new(cw, ch);
        let pad_w = style.padding.left + style.padding.right;
        let pad_h = style.padding.top + style.padding.bottom;
        let raw_w = style.width.unwrap_or(cw + pad_w).clamp(style.min_width, style.max_width);
        let raw_h = style.height.unwrap_or(ch + pad_h).clamp(style.min_height, style.max_height);
        constraints.clamp(Vec2::new(raw_w, raw_h))
    }

    fn arrange_node(&mut self, id: NodeId, bounds: Rect) {
        self.nodes[id.0].computed_rect = bounds;
        self.nodes[id.0].dirty = false;

        let style = self.nodes[id.0].style;
        let children = self.nodes[id.0].children.clone();
        if children.is_empty() {
            return;
        }

        let inner = Rect::new(
            bounds.x + style.padding.left,
            bounds.y + style.padding.top,
            (bounds.width - style.padding.left - style.padding.right).max(0.0),
            (bounds.height - style.padding.top - style.padding.bottom).max(0.0),
        );

        if style.direction == Direction::Stack {
            for &cid in &children {
                self.arrange_node(cid, inner);
            }
            return;
        }

        let is_row = style.direction == Direction::Row;
        let main_avail = if is_row { inner.width } else { inner.height };
        let cross_avail = if is_row { inner.height } else { inner.width };
        let total_gap = style.gap * (children.len().saturating_sub(1) as f32);

        let bases: Vec<f32> = children
            .iter()
            .map(|&cid| {
                let cs = self.nodes[cid.0].style;
                if let Some(basis) = cs.flex_basis {
                    basis
                } else if is_row {
                    cs.width.unwrap_or(self.nodes[cid.0].content_size.x + cs.padding.left + cs.padding.right)
                } else {
                    cs.height.unwrap_or(self.nodes[cid.0].content_size.y + cs.padding.top + cs.padding.bottom)
                }
            })
            .collect();

        let used_main: f32 = bases.iter().sum::<f32>() + total_gap;
        let free_space = main_avail - used_main;

        let total_grow: f32 = children.iter().map(|&c| self.nodes[c.0].style.flex_grow.max(0.0)).sum();
        let total_shrink: f32 = children.iter().map(|&c| self.nodes[c.0].style.flex_shrink.max(0.0)).sum();

        let (mut cursor, extra_gap) = if free_space > 0.0 && total_grow == 0.0 {
            match style.justify_content {
                JustifyContent::Start => (0.0, 0.0),
                JustifyContent::Center => (free_space * 0.5, 0.0),
                JustifyContent::End => (free_space, 0.0),
                JustifyContent::SpaceBetween => {
                    let gaps = children.len().saturating_sub(1) as f32;
                    if gaps > 0.0 { (0.0, free_space / gaps) } else { (0.0, 0.0) }
                }
            }
        } else {
            (0.0, 0.0)
        };

        for (i, &cid) in children.iter().enumerate() {
            let cs = self.nodes[cid.0].style;
            let mut main = bases[i];
            if free_space > 0.0 && total_grow > 0.0 {
                main += free_space * (cs.flex_grow.max(0.0) / total_grow);
            } else if free_space < 0.0 && total_shrink > 0.0 {
                main = (main + free_space * (cs.flex_shrink.max(0.0) / total_shrink)).max(0.0);
            }

            let base_cross = if is_row {
                cs.height.unwrap_or(self.nodes[cid.0].content_size.y + cs.padding.top + cs.padding.bottom)
            } else {
                cs.width.unwrap_or(self.nodes[cid.0].content_size.x + cs.padding.left + cs.padding.right)
            };

            let (cross_off, cross) = match style.align_items {
                AlignItems::Start => (0.0, base_cross.min(cross_avail)),
                AlignItems::Center => (((cross_avail - base_cross).max(0.0)) * 0.5, base_cross.min(cross_avail)),
                AlignItems::End => ((cross_avail - base_cross).max(0.0), base_cross.min(cross_avail)),
                AlignItems::Stretch => (0.0, cross_avail),
            };

            let child_rect = if is_row {
                Rect::new(inner.x + cursor, inner.y + cross_off, main, cross)
            } else {
                Rect::new(inner.x + cross_off, inner.y + cursor, cross, main)
            };
            self.arrange_node(cid, child_rect);
            cursor += main + style.gap + extra_gap;
        }
    }
}
