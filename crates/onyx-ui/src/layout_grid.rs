//! CSS-Grid-inspired 2D layout solver (`TrackSize`, `GridStyle`, `GridItem`).
//!
//! Supports fixed pixel tracks, proportional `Fr` tracks, `MinMax(min, max)` tracks,
//! `Auto` intrinsic tracks, row/column gaps, explicit row/column span placement,
//! dense auto-placement occupancy tracking, and per-cell alignment.

use crate::layout::{AlignItems, Edges};
use crate::math::{Rect, Vec2};

/// Sizing policy for a single grid row or column track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackSize {
    Fixed(f32),
    Fr(f32),
    MinMax(f32, f32),
    Auto,
}

/// Placement specification for an item inside a [`GridContainer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPlacement {
    /// Optional 0-based explicit column start.
    pub col: Option<usize>,
    /// Optional 0-based explicit row start.
    pub row: Option<usize>,
    /// Number of columns spanned (`>= 1`).
    pub col_span: usize,
    /// Number of rows spanned (`>= 1`).
    pub row_span: usize,
}

impl Default for GridPlacement {
    fn default() -> Self {
        Self {
            col: None,
            row: None,
            col_span: 1,
            row_span: 1,
        }
    }
}

/// Container-level CSS Grid configuration.
#[derive(Debug, Clone)]
pub struct GridStyle {
    pub columns: Vec<TrackSize>,
    pub rows: Vec<TrackSize>,
    pub auto_row_size: TrackSize,
    pub col_gap: f32,
    pub row_gap: f32,
    pub padding: Edges,
    pub align_items: AlignItems,
    pub justify_items: AlignItems,
}

impl Default for GridStyle {
    fn default() -> Self {
        Self {
            columns: vec![TrackSize::Fr(1.0)],
            rows: Vec::new(),
            auto_row_size: TrackSize::Auto,
            col_gap: 8.0,
            row_gap: 8.0,
            padding: Edges::ZERO,
            align_items: AlignItems::Stretch,
            justify_items: AlignItems::Stretch,
        }
    }
}

/// Input item for [`compute_grid_layout`].
#[derive(Debug, Clone)]
pub struct GridItem {
    pub id: u64,
    pub intrinsic_size: Vec2,
    pub placement: GridPlacement,
}

/// Solved grid cell rectangle and track coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct GridCellResult {
    pub id: u64,
    pub col: usize,
    pub row: usize,
    pub col_span: usize,
    pub row_span: usize,
    pub rect: Rect,
}

/// Complete solved grid layout output.
#[derive(Debug, Clone)]
pub struct GridLayoutResult {
    pub bounds: Rect,
    pub col_widths: Vec<f32>,
    pub row_heights: Vec<f32>,
    pub cells: Vec<GridCellResult>,
}

/// Computes exact 2D grid coordinates for `items` inside `available`.
pub fn compute_grid_layout(
    style: &GridStyle,
    items: &[GridItem],
    available: Rect,
) -> GridLayoutResult {
    let inner = Rect::new(
        available.x + style.padding.left,
        available.y + style.padding.top,
        (available.width - style.padding.left - style.padding.right).max(0.0),
        (available.height - style.padding.top - style.padding.bottom).max(0.0),
    );

    let num_cols = style.columns.len().max(1);
    let mut occupied: Vec<Vec<bool>> = vec![vec![false; num_cols]; style.rows.len().max(1)];
    let mut placed: Vec<(usize, usize, usize, usize, &GridItem)> = Vec::with_capacity(items.len());

    // Pass 1: place items with explicit coordinates first, then auto-placed items in order.
    let mut cursor_row = 0usize;
    let mut cursor_col = 0usize;

    for item in items {
        let cspan = item.placement.col_span.max(1).min(num_cols);
        let rspan = item.placement.row_span.max(1);

        let (r, c) = if let (Some(er), Some(ec)) = (item.placement.row, item.placement.col) {
            let ec = ec.min(num_cols.saturating_sub(cspan));
            ensure_rows(&mut occupied, er + rspan, num_cols);
            (er, ec)
        } else if let Some(ec) = item.placement.col {
            let ec = ec.min(num_cols.saturating_sub(cspan));
            let mut r = 0usize;
            loop {
                ensure_rows(&mut occupied, r + rspan, num_cols);
                if area_free(&occupied, r, ec, rspan, cspan) {
                    break (r, ec);
                }
                r += 1;
            }
        } else {
            loop {
                ensure_rows(&mut occupied, cursor_row + rspan, num_cols);
                if cursor_col + cspan <= num_cols
                    && area_free(&occupied, cursor_row, cursor_col, rspan, cspan)
                {
                    let found = (cursor_row, cursor_col);
                    cursor_col += cspan;
                    if cursor_col >= num_cols {
                        cursor_col = 0;
                        cursor_row += 1;
                    }
                    break found;
                }
                cursor_col += 1;
                if cursor_col + cspan > num_cols {
                    cursor_col = 0;
                    cursor_row += 1;
                }
            }
        };

        mark_area(&mut occupied, r, c, rspan, cspan);
        placed.push((r, c, rspan, cspan, item));
    }

    let num_rows = occupied.len().max(style.rows.len());
    let mut col_specs = style.columns.clone();
    if col_specs.is_empty() {
        col_specs.push(TrackSize::Fr(1.0));
    }
    let mut row_specs = Vec::with_capacity(num_rows);
    for r in 0..num_rows {
        row_specs.push(style.rows.get(r).copied().unwrap_or(style.auto_row_size));
    }

    // Measure intrinsic demand per track from single-span items.
    let mut col_intrinsic = vec![0.0f32; num_cols];
    let mut row_intrinsic = vec![0.0f32; num_rows];
    for &(r, c, rspan, cspan, item) in &placed {
        if cspan == 1 {
            col_intrinsic[c] = col_intrinsic[c].max(item.intrinsic_size.x);
        }
        if rspan == 1 {
            row_intrinsic[r] = row_intrinsic[r].max(item.intrinsic_size.y);
        }
    }

    let col_widths = solve_tracks(&col_specs, &col_intrinsic, inner.width, style.col_gap);
    let row_heights = solve_tracks(&row_specs, &row_intrinsic, inner.height, style.row_gap);

    let col_offsets = prefix_offsets(&col_widths, style.col_gap, inner.x);
    let row_offsets = prefix_offsets(&row_heights, style.row_gap, inner.y);

    let mut cells = Vec::with_capacity(placed.len());
    for (r, c, rspan, cspan, item) in placed {
        let cell_x = col_offsets[c];
        let cell_y = row_offsets[r];
        let cell_w: f32 = col_widths[c..c + cspan].iter().sum::<f32>()
            + style.col_gap * (cspan.saturating_sub(1) as f32);
        let cell_h: f32 = row_heights[r..r + rspan].iter().sum::<f32>()
            + style.row_gap * (rspan.saturating_sub(1) as f32);

        let (x, w) = align_span(cell_x, cell_w, item.intrinsic_size.x, style.justify_items);
        let (y, h) = align_span(cell_y, cell_h, item.intrinsic_size.y, style.align_items);

        cells.push(GridCellResult {
            id: item.id,
            col: c,
            row: r,
            col_span: cspan,
            row_span: rspan,
            rect: Rect::new(x, y, w, h),
        });
    }

    GridLayoutResult {
        bounds: available,
        col_widths,
        row_heights,
        cells,
    }
}

fn solve_tracks(specs: &[TrackSize], intrinsic: &[f32], available: f32, gap: f32) -> Vec<f32> {
    let n = specs.len();
    if n == 0 {
        return Vec::new();
    }
    let total_gap = gap * (n.saturating_sub(1) as f32);
    let usable = (available - total_gap).max(0.0);

    let mut sizes = vec![0.0f32; n];
    let mut total_fr = 0.0f32;
    let mut used_fixed = 0.0f32;

    for i in 0..n {
        match specs[i] {
            TrackSize::Fixed(px) => {
                sizes[i] = px.max(0.0);
                used_fixed += sizes[i];
            }
            TrackSize::Auto => {
                sizes[i] = intrinsic[i].max(0.0);
                used_fixed += sizes[i];
            }
            TrackSize::MinMax(min_px, max_px) => {
                sizes[i] = intrinsic[i].clamp(min_px.max(0.0), max_px.max(min_px));
                used_fixed += sizes[i];
            }
            TrackSize::Fr(weight) => {
                total_fr += weight.max(0.0);
            }
        }
    }

    let remaining = (usable - used_fixed).max(0.0);
    if total_fr > 0.0 {
        for i in 0..n {
            if let TrackSize::Fr(w) = specs[i] {
                sizes[i] = remaining * (w.max(0.0) / total_fr);
            }
        }
    }

    sizes
}

fn prefix_offsets(sizes: &[f32], gap: f32, origin: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(sizes.len());
    let mut acc = origin;
    for &s in sizes {
        out.push(acc);
        acc += s + gap;
    }
    out
}

fn align_span(start: f32, span: f32, intrinsic: f32, align: AlignItems) -> (f32, f32) {
    match align {
        AlignItems::Stretch => (start, span),
        AlignItems::Start => (start, intrinsic.min(span)),
        AlignItems::Center => {
            let sz = intrinsic.min(span);
            (start + (span - sz) * 0.5, sz)
        }
        AlignItems::End => {
            let sz = intrinsic.min(span);
            (start + (span - sz), sz)
        }
    }
}

fn ensure_rows(grid: &mut Vec<Vec<bool>>, target_rows: usize, cols: usize) {
    while grid.len() < target_rows {
        grid.push(vec![false; cols]);
    }
}

fn area_free(grid: &[Vec<bool>], r: usize, c: usize, rspan: usize, cspan: usize) -> bool {
    for rr in r..r + rspan {
        for cc in c..c + cspan {
            if grid[rr][cc] {
                return false;
            }
        }
    }
    true
}

fn mark_area(grid: &mut [Vec<bool>], r: usize, c: usize, rspan: usize, cspan: usize) {
    for rr in r..r + rspan {
        for cc in c..c + cspan {
            grid[rr][cc] = true;
        }
    }
}
