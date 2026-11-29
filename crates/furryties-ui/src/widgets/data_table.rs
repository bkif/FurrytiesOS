//! Virtualized sortable & column-resizable Liquid Glass data table widget.
//!
//! Used by `furryties-monitor` (process table), `furryties-files` (detail directory view),
//! and `furryties-pkg` (package browser) with multi-column sorting, live column width
//! dragging, sticky header rendering, and O(log N) virtualized row projection.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::renderer::batch::GpuDrawBatch;
use crate::virtual_list::VirtualListState;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Horizontal alignment for a [`TableColumn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Sort direction for the active sort column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    pub const fn toggled(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// Definition of a single column inside [`DataTable`].
#[derive(Debug, Clone)]
pub struct TableColumn {
    pub key: String,
    pub title: String,
    pub width: f32,
    pub min_width: f32,
    pub max_width: f32,
    pub align: ColumnAlign,
    pub sortable: bool,
    pub resizable: bool,
}

impl TableColumn {
    pub fn new(key: impl Into<String>, title: impl Into<String>, width: f32) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            width: width.max(40.0),
            min_width: 48.0,
            max_width: 640.0,
            align: ColumnAlign::Left,
            sortable: true,
            resizable: true,
        }
    }
}

/// Generic row payload paired with pre-formatted cell display strings and numeric sort keys.
#[derive(Debug, Clone)]
pub struct TableRow {
    pub id: u64,
    pub cells: Vec<String>,
    pub numeric_keys: Vec<Option<f64>>,
}

/// Interaction event emitted by [`DataTable`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableEvent {
    SortChanged { column_index: usize, order: SortOrder },
    RowActivated(u64),
    SelectionChanged(Vec<u64>),
    ColumnResized { column_index: usize, width_px: u32 },
}

/// Full-featured virtualized Liquid Glass data table.
#[derive(Debug, Clone)]
pub struct DataTable {
    pub id: u64,
    pub columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    sorted_indices: Vec<usize>,
    pub sort_column: Option<usize>,
    pub sort_order: SortOrder,
    pub header_height: f32,
    pub row_height: f32,
    pub list: VirtualListState,
    resizing_col: Option<(usize, f32, f32)>,
}

impl DataTable {
    pub fn new(id: u64, columns: Vec<TableColumn>, viewport_height: f32) -> Self {
        Self {
            id,
            columns,
            rows: Vec::new(),
            sorted_indices: Vec::new(),
            sort_column: None,
            sort_order: SortOrder::Ascending,
            header_height: 34.0,
            row_height: 30.0,
            list: VirtualListState::uniform(0, 30.0, viewport_height),
            resizing_col: None,
        }
    }

    pub fn set_rows(&mut self, rows: Vec<TableRow>) {
        self.rows = rows;
        self.rebuild_order();
        self.list.reset_uniform(self.sorted_indices.len(), self.row_height);
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn row_at_display(&self, display_index: usize) -> Option<&TableRow> {
        self.sorted_indices
            .get(display_index)
            .and_then(|&orig| self.rows.get(orig))
    }

    /// Sorts the table by `col_idx`, toggling direction if already sorting on that column.
    pub fn toggle_sort(&mut self, col_idx: usize) -> Option<TableEvent> {
        if col_idx >= self.columns.len() || !self.columns[col_idx].sortable {
            return None;
        }
        if self.sort_column == Some(col_idx) {
            self.sort_order = self.sort_order.toggled();
        } else {
            self.sort_column = Some(col_idx);
            self.sort_order = SortOrder::Ascending;
        }
        self.rebuild_order();
        Some(TableEvent::SortChanged {
            column_index: col_idx,
            order: self.sort_order,
        })
    }

    /// Starts resizing column `col_idx` from pointer X `start_x`.
    pub fn begin_resize(&mut self, col_idx: usize, start_x: f32) {
        if let Some(col) = self.columns.get(col_idx) {
            if col.resizable {
                self.resizing_col = Some((col_idx, start_x, col.width));
            }
        }
    }

    /// Updates column width during an active drag resize.
    pub fn drag_resize(&mut self, current_x: f32) -> Option<TableEvent> {
        let (col_idx, start_x, orig_w) = self.resizing_col?;
        let col = self.columns.get_mut(col_idx)?;
        col.width = (orig_w + (current_x - start_x)).clamp(col.min_width, col.max_width);
        Some(TableEvent::ColumnResized {
            column_index: col_idx,
            width_px: col.width.round() as u32,
        })
    }

    pub fn end_resize(&mut self) {
        self.resizing_col = None;
    }

    /// Handles a click inside `table_rect` on either column headers or visible data rows.
    pub fn click(&mut self, pos: Vec2, table_rect: Rect, ctrl: bool) -> Option<TableEvent> {
        let header_rect = Rect::new(table_rect.x, table_rect.y, table_rect.width, self.header_height);
        if header_rect.contains(pos) {
            let mut x = table_rect.x + 8.0;
            for (idx, col) in self.columns.iter().enumerate() {
                if pos.x >= x && pos.x < x + col.width {
                    return self.toggle_sort(idx);
                }
                x += col.width;
            }
            return None;
        }

        let body_rect = Rect::new(
            table_rect.x,
            table_rect.y + self.header_height,
            table_rect.width,
            (table_rect.height - self.header_height).max(0.0),
        );
        if !body_rect.contains(pos) {
            return None;
        }
        let local_y = (pos.y - body_rect.y) + self.list.scroll_y;
        let display_idx = self.list.row_at_offset(local_y)?;
        if ctrl {
            self.list.toggle_select(display_idx);
        } else {
            self.list.selected.clear();
            self.list.selected.insert(display_idx);
            self.list.focused_index = Some(display_idx);
        }
        let ids: Vec<u64> = self
            .list
            .selected
            .iter()
            .filter_map(|&di| self.row_at_display(di).map(|r| r.id))
            .collect();
        Some(TableEvent::SelectionChanged(ids))
    }

    fn rebuild_order(&mut self) {
        self.sorted_indices = (0..self.rows.len()).collect();
        let Some(col) = self.sort_column else {
            return;
        };
        let asc = self.sort_order == SortOrder::Ascending;
        self.sorted_indices.sort_by(|&a, &b| {
            let ra = &self.rows[a];
            let rb = &self.rows[b];
            let cmp = match (
                ra.numeric_keys.get(col).copied().flatten(),
                rb.numeric_keys.get(col).copied().flatten(),
            ) {
                (Some(na), Some(nb)) => na
                    .partial_cmp(&nb)
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => {
                    let sa = ra.cells.get(col).map(String::as_str).unwrap_or("");
                    let sb = rb.cells.get(col).map(String::as_str).unwrap_or("");
                    sa.to_ascii_lowercase().cmp(&sb.to_ascii_lowercase())
                }
            };
            if asc {
                cmp
            } else {
                cmp.reverse()
            }
        });
    }
}

impl StatefulWidget for DataTable {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.list.update(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, CornerRadii::uniform(12.0), ctx.theme.glass, z);

        // Sticky header band
        let header = Rect::new(rect.x, rect.y, rect.width, self.header_height);
        batch.push_quad(
            header,
            CornerRadii {
                top_left: 12.0,
                top_right: 12.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.88),
            0.0,
            z + 0.1,
        );

        let body = Rect::new(
            rect.x,
            rect.y + self.header_height,
            rect.width,
            (rect.height - self.header_height).max(0.0),
        );
        for vrow in self.list.visible_items(body) {
            if vrow.screen_rect.y + vrow.screen_rect.height < body.y
                || vrow.screen_rect.y > body.y + body.height
            {
                continue;
            }
            let bg = if vrow.selected {
                ColorRGBA::from_hex(&ctx.theme.primary_container, 0.65)
            } else if vrow.index % 2 == 1 {
                ColorRGBA::from_hex(&ctx.theme.surface_container, 0.25)
            } else {
                ColorRGBA::new(0.0, 0.0, 0.0, 0.0)
            };
            if bg.a > 0.01 {
                batch.push_quad(vrow.screen_rect, CornerRadii::ZERO, bg, 0.0, z + 0.15);
            }
        }

        // Subtle column divider lines
        let mut cx = rect.x + 8.0;
        let div_col = ColorRGBA::from_hex(&ctx.theme.outline, 0.15);
        for col in self.columns.iter().take(self.columns.len().saturating_sub(1)) {
            cx += col.width;
            if cx < rect.x + rect.width - 4.0 {
                batch.push_quad(
                    Rect::new(cx, rect.y + 4.0, 1.0, rect.height - 8.0),
                    CornerRadii::ZERO,
                    div_col,
                    0.0,
                    z + 0.2,
                );
            }
        }
    }
}
