//! Two-pass constraint-based Flexbox layout engine (`Row`, `Column`, `Stack`).

use crate::math::{Rect, Vec2};

/// Primary axis direction for a flex container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Column,
    Row,
    Stack,
}

/// Cross-axis alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// Main-axis distribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

/// Padding in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const ZERO: Self = Self::all(0.0);

    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
}

/// Layout style properties for a node.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayoutStyle {
    pub direction: Direction,
    pub padding: Edges,
    pub gap: f32,
    pub flex_grow: f32,
    pub align_items: AlignItems,
    pub justify_content: JustifyContent,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: f32,
    pub min_height: f32,
}

/// Input node for the two-pass Flexbox solver.
#[derive(Debug, Clone)]
pub struct LayoutNode {
    pub id: u64,
    pub style: LayoutStyle,
    pub intrinsic_size: Vec2,
    pub children: Vec<LayoutNode>,
}

/// Computed layout rectangle tree.
#[derive(Debug, Clone)]
pub struct LayoutResult {
    pub id: u64,
    pub rect: Rect,
    pub children: Vec<LayoutResult>,
}

/// Computes layout for `root` constrained within `available` bounds.
pub fn compute_layout(root: &LayoutNode, available: Rect) -> LayoutResult {
    let measured = measure(root);
    arrange(root, &measured, available)
}

struct MeasuredNode {
    size: Vec2,
    children: Vec<MeasuredNode>,
}

fn measure(node: &LayoutNode) -> MeasuredNode {
    let measured_children: Vec<MeasuredNode> = node.children.iter().map(measure).collect();
    let pad_w = node.style.padding.left + node.style.padding.right;
    let pad_h = node.style.padding.top + node.style.padding.bottom;

    let (content_w, content_h) = if measured_children.is_empty() {
        (node.intrinsic_size.x, node.intrinsic_size.y)
    } else {
        let gap_total = node.style.gap * (measured_children.len().saturating_sub(1) as f32);
        match node.style.direction {
            Direction::Row => {
                let w: f32 = measured_children.iter().map(|c| c.size.x).sum::<f32>() + gap_total;
                let h: f32 = measured_children
                    .iter()
                    .map(|c| c.size.y)
                    .fold(0.0, f32::max);
                (w, h)
            }
            Direction::Column => {
                let w: f32 = measured_children
                    .iter()
                    .map(|c| c.size.x)
                    .fold(0.0, f32::max);
                let h: f32 = measured_children.iter().map(|c| c.size.y).sum::<f32>() + gap_total;
                (w, h)
            }
            Direction::Stack => {
                let w: f32 = measured_children
                    .iter()
                    .map(|c| c.size.x)
                    .fold(0.0, f32::max);
                let h: f32 = measured_children
                    .iter()
                    .map(|c| c.size.y)
                    .fold(0.0, f32::max);
                (w, h)
            }
        }
    };

    let width = node
        .style
        .width
        .unwrap_or(content_w + pad_w)
        .max(node.style.min_width);
    let height = node
        .style
        .height
        .unwrap_or(content_h + pad_h)
        .max(node.style.min_height);

    MeasuredNode {
        size: Vec2::new(width, height),
        children: measured_children,
    }
}

fn arrange(node: &LayoutNode, measured: &MeasuredNode, bounds: Rect) -> LayoutResult {
    let inner = Rect::new(
        bounds.x + node.style.padding.left,
        bounds.y + node.style.padding.top,
        (bounds.width - node.style.padding.left - node.style.padding.right).max(0.0),
        (bounds.height - node.style.padding.top - node.style.padding.bottom).max(0.0),
    );

    if node.children.is_empty() {
        return LayoutResult {
            id: node.id,
            rect: bounds,
            children: Vec::new(),
        };
    }

    if node.style.direction == Direction::Stack {
        let children = node
            .children
            .iter()
            .zip(measured.children.iter())
            .map(|(child, mc)| arrange(child, mc, inner))
            .collect();
        return LayoutResult {
            id: node.id,
            rect: bounds,
            children,
        };
    }

    let is_row = node.style.direction == Direction::Row;
    let main_avail = if is_row { inner.width } else { inner.height };
    let cross_avail = if is_row { inner.height } else { inner.width };
    let gap = node.style.gap;
    let total_gap = gap * (node.children.len().saturating_sub(1) as f32);

    let fixed_main: f32 = measured
        .children
        .iter()
        .map(|mc| if is_row { mc.size.x } else { mc.size.y })
        .sum();
    let total_grow: f32 = node.children.iter().map(|c| c.style.flex_grow.max(0.0)).sum();
    let remaining = (main_avail - fixed_main - total_gap).max(0.0);

    let (mut cursor, extra_gap) = if total_grow > 0.0 {
        (0.0, 0.0)
    } else {
        match node.style.justify_content {
            JustifyContent::Start => (0.0, 0.0),
            JustifyContent::Center => (remaining * 0.5, 0.0),
            JustifyContent::End => (remaining, 0.0),
            JustifyContent::SpaceBetween => {
                let gaps = node.children.len().saturating_sub(1) as f32;
                if gaps > 0.0 {
                    (0.0, remaining / gaps)
                } else {
                    (0.0, 0.0)
                }
            }
        }
    };

    let mut laid_out = Vec::with_capacity(node.children.len());
    for (child, mc) in node.children.iter().zip(measured.children.iter()) {
        let base_main = if is_row { mc.size.x } else { mc.size.y };
        let grow_main = if total_grow > 0.0 {
            remaining * (child.style.flex_grow.max(0.0) / total_grow)
        } else {
            0.0
        };
        let child_main = base_main + grow_main;
        let base_cross = if is_row { mc.size.y } else { mc.size.x };
        let (cross_offset, child_cross) = match node.style.align_items {
            AlignItems::Start => (0.0, base_cross.min(cross_avail)),
            AlignItems::Center => (
                ((cross_avail - base_cross).max(0.0)) * 0.5,
                base_cross.min(cross_avail),
            ),
            AlignItems::End => (
                (cross_avail - base_cross).max(0.0),
                base_cross.min(cross_avail),
            ),
            AlignItems::Stretch => (0.0, cross_avail),
        };

        let child_rect = if is_row {
            Rect::new(
                inner.x + cursor,
                inner.y + cross_offset,
                child_main,
                child_cross,
            )
        } else {
            Rect::new(
                inner.x + cross_offset,
                inner.y + cursor,
                child_cross,
                child_main,
            )
        };

        laid_out.push(arrange(child, mc, child_rect));
        cursor += child_main + gap + extra_gap;
    }

    LayoutResult {
        id: node.id,
        rect: bounds,
        children: laid_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flex_row_distributes_grow_space() {
        let root = LayoutNode {
            id: 1,
            style: LayoutStyle {
                direction: Direction::Row,
                gap: 10.0,
                align_items: AlignItems::Stretch,
                ..Default::default()
            },
            intrinsic_size: Vec2::ZERO,
            children: vec![
                LayoutNode {
                    id: 2,
                    style: LayoutStyle {
                        width: Some(100.0),
                        ..Default::default()
                    },
                    intrinsic_size: Vec2::new(100.0, 40.0),
                    children: vec![],
                },
                LayoutNode {
                    id: 3,
                    style: LayoutStyle {
                        flex_grow: 1.0,
                        ..Default::default()
                    },
                    intrinsic_size: Vec2::new(0.0, 40.0),
                    children: vec![],
                },
            ],
        };

        let res = compute_layout(&root, Rect::new(0.0, 0.0, 500.0, 40.0));
        assert_eq!(res.children[0].rect.width, 100.0);
        assert_eq!(res.children[1].rect.x, 110.0);
        assert_eq!(res.children[1].rect.width, 390.0);
    }
}
