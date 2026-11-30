//! Dynamic font zoom (`Ctrl++` / `Ctrl+-` / `Ctrl+0`) & split-pane geometry
//! controller for `furryties-term`.
//!
//! Computes DPI-scaled monospace cell metrics, snaps zoom adjustments cleanly,
//! recalculates `(cols, rows)` for every leaf pane inside a [`SplitNode`] tree,
//! and emits structured PTY resize targets (`TIOCSWINSZ`) whenever font size or
//! split ratios change.

use crate::splits::{SplitAxis, SplitNode};
use furryties_ui::math::Rect;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Monospace glyph cell dimensions derived from font point size and output DPI scale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CellMetrics {
    pub font_size_pt: f32,
    pub dpi_scale: f32,
    pub cell_width_px: f32,
    pub cell_height_px: f32,
    pub baseline_px: f32,
    pub line_height_ratio: f32,
}

impl CellMetrics {
    /// Computes crisp pixel-aligned monospace cell dimensions for JetBrains Mono / Nerd Font.
    pub fn compute(font_size_pt: f32, dpi_scale: f32, line_height_ratio: f32) -> Self {
        let pt = font_size_pt.clamp(6.0, 42.0);
        let scale = dpi_scale.clamp(0.5, 4.0);
        let ratio = line_height_ratio.clamp(1.0, 2.0);
        let px_em = pt * (96.0 / 72.0) * scale;
        let cell_width_px = (px_em * 0.60).round().max(4.0);
        let cell_height_px = (px_em * ratio).round().max(8.0);
        let baseline_px = (cell_height_px * 0.78).round();
        Self {
            font_size_pt: pt,
            dpi_scale: scale,
            cell_width_px,
            cell_height_px,
            baseline_px,
            line_height_ratio: ratio,
        }
    }

    /// Calculates `(cols, rows)` fitting inside `pane_rect` after subtracting inner padding.
    pub fn grid_dimensions_for_rect(self, pane_rect: Rect, padding_px: f32) -> (u16, u16) {
        let usable_w = (pane_rect.width - 2.0 * padding_px).max(self.cell_width_px);
        let usable_h = (pane_rect.height - 2.0 * padding_px).max(self.cell_height_px);
        let cols = (usable_w / self.cell_width_px).floor().clamp(2.0, 1000.0) as u16;
        let rows = (usable_h / self.cell_height_px).floor().clamp(1.0, 500.0) as u16;
        (cols, rows)
    }
}

/// Target PTY grid geometry produced for one terminal pane after a zoom or split resize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneResizeTarget {
    pub pane_id: u64,
    pub bounds: Rect,
    pub cols: u16,
    pub rows: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

/// Stateful font zoom controller (`Ctrl++` / `Ctrl+-` / `Ctrl+0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FontZoomController {
    pub default_pt: f32,
    pub current_pt: f32,
    pub min_pt: f32,
    pub max_pt: f32,
    pub step_pt: f32,
    pub dpi_scale: f32,
    pub line_height_ratio: f32,
    pub pane_padding_px: f32,
}

impl Default for FontZoomController {
    fn default() -> Self {
        Self::new(13.0, 1.0)
    }
}

impl FontZoomController {
    pub fn new(default_pt: f32, dpi_scale: f32) -> Self {
        let base = default_pt.clamp(6.0, 36.0);
        Self {
            default_pt: base,
            current_pt: base,
            min_pt: 7.0,
            max_pt: 36.0,
            step_pt: 1.0,
            dpi_scale: dpi_scale.clamp(0.5, 4.0),
            line_height_ratio: 1.22,
            pane_padding_px: 8.0,
        }
    }

    pub fn metrics(&self) -> CellMetrics {
        CellMetrics::compute(self.current_pt, self.dpi_scale, self.line_height_ratio)
    }

    /// Increases font size by one step (`Ctrl++`), returning `true` if changed.
    pub fn zoom_in(&mut self) -> bool {
        let next = (self.current_pt + self.step_pt).clamp(self.min_pt, self.max_pt);
        let changed = (next - self.current_pt).abs() > 0.01;
        self.current_pt = next;
        changed
    }

    /// Decreases font size by one step (`Ctrl+-`), returning `true` if changed.
    pub fn zoom_out(&mut self) -> bool {
        let next = (self.current_pt - self.step_pt).clamp(self.min_pt, self.max_pt);
        let changed = (next - self.current_pt).abs() > 0.01;
        self.current_pt = next;
        changed
    }

    /// Resets font size to `default_pt` (`Ctrl+0`), returning `true` if changed.
    pub fn reset_zoom(&mut self) -> bool {
        let changed = (self.current_pt - self.default_pt).abs() > 0.01;
        self.current_pt = self.default_pt;
        changed
    }

    pub fn set_dpi_scale(&mut self, dpi_scale: f32) -> bool {
        let clamped = dpi_scale.clamp(0.5, 4.0);
        let changed = (clamped - self.dpi_scale).abs() > 0.005;
        self.dpi_scale = clamped;
        changed
    }

    /// Computes exact `(cols, rows)` and pixel extents for every leaf pane in `tree`.
    pub fn compute_pane_geometries(
        &self,
        tree: &SplitNode,
        viewport: Rect,
        divider_px: f32,
    ) -> Vec<PaneResizeTarget> {
        let metrics = self.metrics();
        let mut rects = BTreeMap::new();
        collect_leaf_rects(tree, viewport, divider_px, &mut rects);

        rects
            .into_iter()
            .map(|(pane_id, bounds)| {
                let (cols, rows) = metrics.grid_dimensions_for_rect(bounds, self.pane_padding_px);
                PaneResizeTarget {
                    pane_id,
                    bounds,
                    cols,
                    rows,
                    pixel_width: (cols as f32 * metrics.cell_width_px).round() as u16,
                    pixel_height: (rows as f32 * metrics.cell_height_px).round() as u16,
                }
            })
            .collect()
    }
}

/// Adjusts the nearest ancestor split ratio for `pane_id` along `axis` by `delta_ratio`.
pub fn keyboard_resize_split(
    node: &mut SplitNode,
    pane_id: u64,
    axis: SplitAxis,
    delta_ratio: f32,
) -> bool {
    match node {
        SplitNode::Leaf { .. } => false,
        SplitNode::Branch {
            axis: node_axis,
            ratio,
            first,
            second,
        } => {
            let in_first = first.contains_pane(pane_id);
            let in_second = second.contains_pane(pane_id);
            if !in_first && !in_second {
                return false;
            }
            // Prefer resizing the deepest matching split branch first
            let child_resized = if in_first {
                keyboard_resize_split(first, pane_id, axis, delta_ratio)
            } else {
                keyboard_resize_split(second, pane_id, axis, delta_ratio)
            };
            if child_resized {
                return true;
            }
            if *node_axis == axis {
                let signed = if in_first { delta_ratio } else { -delta_ratio };
                *ratio = (*ratio + signed).clamp(0.15, 0.85);
                return true;
            }
            false
        }
    }
}

fn collect_leaf_rects(node: &SplitNode, area: Rect, divider_px: f32, out: &mut BTreeMap<u64, Rect>) {
    match node {
        SplitNode::Leaf { pane_id } => {
            out.insert(*pane_id, area);
        }
        SplitNode::Branch {
            axis,
            ratio,
            first,
            second,
        } => {
            let r = ratio.clamp(0.15, 0.85);
            let div = divider_px.max(0.0);
            match axis {
                SplitAxis::Vertical => {
                    let usable = (area.width - div).max(2.0);
                    let w1 = (usable * r).floor();
                    let w2 = (usable - w1).max(1.0);
                    collect_leaf_rects(first, Rect::new(area.x, area.y, w1, area.height), div, out);
                    collect_leaf_rects(
                        second,
                        Rect::new(area.x + w1 + div, area.y, w2, area.height),
                        div,
                        out,
                    );
                }
                SplitAxis::Horizontal => {
                    let usable = (area.height - div).max(2.0);
                    let h1 = (usable * r).floor();
                    let h2 = (usable - h1).max(1.0);
                    collect_leaf_rects(first, Rect::new(area.x, area.y, area.width, h1), div, out);
                    collect_leaf_rects(
                        second,
                        Rect::new(area.x, area.y + h1 + div, area.width, h2),
                        div,
                        out,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_zoom_recalculates_cols_and_rows_monotonically() {
        let mut zoom = FontZoomController::new(13.0, 1.0);
        let mut tree = SplitNode::leaf(1);
        tree.split_pane(1, SplitAxis::Vertical, 2);

        let viewport = Rect::new(0.0, 0.0, 1600.0, 900.0);
        let base = zoom.compute_pane_geometries(&tree, viewport, 4.0);
        assert_eq!(base.len(), 2);

        assert!(zoom.zoom_in());
        assert!(zoom.zoom_in());
        let zoomed = zoom.compute_pane_geometries(&tree, viewport, 4.0);
        assert!(zoomed[0].cols < base[0].cols);
        assert!(zoomed[0].rows < base[0].rows);

        assert!(zoom.reset_zoom());
        let restored = zoom.compute_pane_geometries(&tree, viewport, 4.0);
        assert_eq!(restored[0].cols, base[0].cols);
    }

    #[test]
    fn keyboard_split_resize_clamps_ratio_and_updates_pane_widths() {
        let zoom = FontZoomController::new(12.0, 1.0);
        let mut tree = SplitNode::leaf(10);
        tree.split_pane(10, SplitAxis::Vertical, 20);

        assert!(keyboard_resize_split(&mut tree, 10, SplitAxis::Vertical, 0.15));
        let targets = zoom.compute_pane_geometries(&tree, Rect::new(0.0, 0.0, 1004.0, 600.0), 4.0);
        let p10 = targets.iter().find(|t| t.pane_id == 10).unwrap();
        let p20 = targets.iter().find(|t| t.pane_id == 20).unwrap();
        assert!(p10.bounds.width > p20.bounds.width);
        assert!(p10.cols > p20.cols);
    }
}
