//! Soft-wrap-aware terminal resize & line reflow engine preserving logical
//! wrapped paragraphs and recalculating cursor coordinates accurately.

use crate::grid::buffer::{Cell, GridRow};

/// Output of reflowing scrollback + visible rows onto a new `(new_cols, new_rows)` viewport.
#[derive(Debug)]
pub struct ReflowOutcome {
    pub scrollback: Vec<GridRow>,
    pub screen: Vec<GridRow>,
    pub cursor_row: usize,
    pub cursor_col: usize,
}

/// Reflows `all_rows` (oldest scrollback first, followed by active screen rows)
/// into `new_cols x new_rows`, maintaining soft-wrapped logical lines and
/// tracking the cursor's original `(abs_cursor_row, cursor_col)` position.
pub fn reflow_grid(
    all_rows: Vec<GridRow>,
    abs_cursor_row: usize,
    cursor_col: usize,
    new_cols: usize,
    new_rows: usize,
    blank_cell: Cell,
) -> ReflowOutcome {
    let new_cols = new_cols.max(1);
    let new_rows = new_rows.max(1);

    // Group contiguous soft-wrapped physical rows into logical paragraphs.
    let mut reflowed: Vec<GridRow> = Vec::with_capacity(all_rows.len());
    let mut new_cursor_abs_row = 0usize;
    let mut new_cursor_col = 0usize;
    let mut cursor_tracked = false;

    let mut i = 0usize;
    while i < all_rows.len() {
        let mut logical_cells: Vec<Cell> = Vec::new();
        let mut cursor_offset_in_para: Option<usize> = None;
        let mut para_prompt_mark = all_rows[i].prompt_mark;

        loop {
            let row = &all_rows[i];
            if para_prompt_mark.is_none() {
                para_prompt_mark = row.prompt_mark;
            }
            let row_len = if row.wrapped {
                row.cells.len()
            } else {
                row.content_len()
            };

            if i == abs_cursor_row {
                cursor_offset_in_para = Some(logical_cells.len() + cursor_col);
            }

            let take_len = if i == abs_cursor_row && !row.wrapped {
                row_len.max(cursor_col)
            } else {
                row_len
            };

            for c_idx in 0..take_len {
                let cell = row.cells.get(c_idx).copied().unwrap_or(blank_cell);
                logical_cells.push(cell);
            }

            let was_wrapped = row.wrapped;
            i += 1;
            if !was_wrapped || i >= all_rows.len() {
                break;
            }
        }

        // Split the logical paragraph into physical rows of `new_cols`.
        if logical_cells.is_empty() {
            if cursor_offset_in_para.is_some() {
                new_cursor_abs_row = reflowed.len();
                new_cursor_col = 0;
                cursor_tracked = true;
            }
            let mut r = GridRow::blank(new_cols, blank_cell);
            r.prompt_mark = para_prompt_mark;
            reflowed.push(r);
            continue;
        }

        let start_row_idx = reflowed.len();
        let total_chunks = (logical_cells.len() + new_cols - 1) / new_cols;
        for chunk_idx in 0..total_chunks {
            let lo = chunk_idx * new_cols;
            let hi = (lo + new_cols).min(logical_cells.len());
            let mut cells = vec![blank_cell; new_cols];
            for (dst, src) in cells.iter_mut().zip(&logical_cells[lo..hi]) {
                *dst = *src;
            }
            reflowed.push(GridRow {
                cells,
                wrapped: chunk_idx + 1 < total_chunks,
                dirty: true,
                prompt_mark: if chunk_idx == 0 {
                    para_prompt_mark
                } else {
                    None
                },
            });
        }

        if let Some(offset) = cursor_offset_in_para {
            let extra_row = offset / new_cols;
            let col_in_row = offset % new_cols;
            new_cursor_abs_row = (start_row_idx + extra_row).min(reflowed.len().saturating_sub(1));
            new_cursor_col = col_in_row.min(new_cols.saturating_sub(1));
            cursor_tracked = true;
        }
    }

    if !cursor_tracked {
        new_cursor_abs_row = reflowed.len().saturating_sub(1);
        new_cursor_col = 0;
    }

    // Pad with blank rows if total reflowed rows < new_rows.
    while reflowed.len() < new_rows {
        reflowed.push(GridRow::blank(new_cols, blank_cell));
    }

    let split_at = reflowed.len().saturating_sub(new_rows);
    let screen = reflowed.split_off(split_at);
    let scrollback = reflowed;

    let screen_cursor_row = new_cursor_abs_row
        .saturating_sub(split_at)
        .min(new_rows - 1);

    ReflowOutcome {
        scrollback,
        screen,
        cursor_row: screen_cursor_row,
        cursor_col: new_cursor_col.min(new_cols - 1),
    }
}
