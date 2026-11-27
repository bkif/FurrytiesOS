//! Recursive split-pane tree and multi-tab terminal controller.

use onyx_ui::math::Rect;

/// Split direction for a terminal pane container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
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
    pub fn layout(&self, area: Rect, out: &mut Vec<(u64, Rect)>) {
        match self {
            Self::Leaf { pane_id } => out.push((*pane_id, area)),
            Self::Branch {
                axis,
                ratio,
                first,
                second,
            } => {
                let r = ratio.clamp(0.15, 0.85);
                match axis {
                    SplitAxis::Vertical => {
                        let w1 = area.width * r;
                        first.layout(Rect::new(area.x, area.y, w1, area.height), out);
                        second.layout(
                            Rect::new(area.x + w1, area.y, area.width - w1, area.height),
                            out,
                        );
                    }
                    SplitAxis::Horizontal => {
                        let h1 = area.height * r;
                        first.layout(Rect::new(area.x, area.y, area.width, h1), out);
                        second.layout(
                            Rect::new(area.x, area.y + h1, area.width, area.height - h1),
                            out,
                        );
                    }
                }
            }
        }
    }
}
