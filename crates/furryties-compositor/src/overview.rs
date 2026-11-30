//! Interactive Exposé / Overview layout solver for `furryties-compositor`.
//!
//! Computes aspect-ratio-preserving thumbnail slots for all active windows across
//! workspaces, animates transitions via [`Spring1D`], renders workspace indicator
//! pills, and supports 2D arrow-key navigation, pointer hover boost, click-to-focus,
//! and close-button hit testing.

use crate::wayland::xdg::XdgWindow;
use furryties_ipc::protocol::Direction;
use furryties_ui::math::{Rect, Vec2};
use furryties_ui::physics::{Spring1D, SpringConfig};
use serde::{Deserialize, Serialize};

/// Scope of windows displayed when Overview mode is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverviewScope {
    /// Only windows belonging to the specified workspace (`1..=9`).
    Workspace(u8),
    /// Windows across all non-empty workspaces.
    AllWorkspaces,
}

/// Visual configuration governing Overview padding, gaps, and workspace pill bar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OverviewLayoutConfig {
    pub outer_padding: f32,
    pub cell_gap: f32,
    pub workspace_strip_height: f32,
    pub close_button_size: f32,
    pub hover_scale_boost: f32,
}

impl Default for OverviewLayoutConfig {
    fn default() -> Self {
        Self {
            outer_padding: 40.0,
            cell_gap: 24.0,
            workspace_strip_height: 44.0,
            close_button_size: 24.0,
            hover_scale_boost: 1.045,
        }
    }
}

/// Animated window thumbnail slot inside the Overview grid.
#[derive(Debug, Clone)]
pub struct OverviewSlot {
    pub window_id: u64,
    pub workspace_id: u8,
    pub app_id: String,
    pub title: String,
    pub source_rect: Rect,
    pub target_rect: Rect,
    pub grid_row: usize,
    pub grid_col: usize,
    x_spring: Spring1D,
    y_spring: Spring1D,
    w_spring: Spring1D,
    h_spring: Spring1D,
    pub hover_scale: Spring1D,
}

impl OverviewSlot {
    pub fn new(win: &XdgWindow, target_rect: Rect, grid_row: usize, grid_col: usize) -> Self {
        let src = win.geometry.current();
        let mut x_spring = Spring1D::new(src.x, SpringConfig::FLUID);
        let mut y_spring = Spring1D::new(src.y, SpringConfig::FLUID);
        let mut w_spring = Spring1D::new(src.width.max(1.0), SpringConfig::FLUID);
        let mut h_spring = Spring1D::new(src.height.max(1.0), SpringConfig::FLUID);
        x_spring.set_target(target_rect.x);
        y_spring.set_target(target_rect.y);
        w_spring.set_target(target_rect.width.max(1.0));
        h_spring.set_target(target_rect.height.max(1.0));

        Self {
            window_id: win.id,
            workspace_id: win.workspace_id,
            app_id: win.app_id.clone(),
            title: win.title.clone(),
            source_rect: src,
            target_rect,
            grid_row,
            grid_col,
            x_spring,
            y_spring,
            w_spring,
            h_spring,
            hover_scale: Spring1D::new(1.0, SpringConfig::SNAPPY),
        }
    }

    pub fn set_target_rect(&mut self, rect: Rect, row: usize, col: usize) {
        self.target_rect = rect;
        self.grid_row = row;
        self.grid_col = col;
        self.x_spring.set_target(rect.x);
        self.y_spring.set_target(rect.y);
        self.w_spring.set_target(rect.width.max(1.0));
        self.h_spring.set_target(rect.height.max(1.0));
    }

    /// Advances all slot springs by `dt` seconds and returns `true` while still animating.
    pub fn step(&mut self, dt: f32) -> bool {
        self.x_spring.step(dt);
        self.y_spring.step(dt);
        self.w_spring.step(dt);
        self.h_spring.step(dt);
        self.hover_scale.step(dt);
        !self.is_settled()
    }

    pub fn is_settled(&self) -> bool {
        self.x_spring.is_at_rest()
            && self.y_spring.is_at_rest()
            && self.w_spring.is_at_rest()
            && self.h_spring.is_at_rest()
            && self.hover_scale.is_at_rest()
    }

    /// Returns the live interpolated thumbnail rectangle including hover scale expansion.
    pub fn current_rect(&self) -> Rect {
        let base_w = self.w_spring.value.max(1.0);
        let base_h = self.h_spring.value.max(1.0);
        let scale = self.hover_scale.value.clamp(0.85, 1.25);
        let scaled_w = base_w * scale;
        let scaled_h = base_h * scale;
        let dx = (scaled_w - base_w) * 0.5;
        let dy = (scaled_h - base_h) * 0.5;
        Rect::new(
            self.x_spring.value - dx,
            self.y_spring.value - dy,
            scaled_w,
            scaled_h,
        )
    }

    /// Returns the top-right close badge hit rectangle for this thumbnail slot.
    pub fn close_button_rect(&self, button_size: f32) -> Rect {
        let r = self.current_rect();
        let pad = 8.0;
        Rect::new(
            (r.x + r.width - button_size - pad).max(r.x),
            r.y + pad,
            button_size,
            button_size,
        )
    }
}

/// Interactive workspace selector pill rendered along the top Overview strip.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspacePillSlot {
    pub workspace_id: u8,
    pub window_count: usize,
    pub active: bool,
    pub rect: Rect,
}

/// Outcome returned when the user interacts with Overview via pointer or keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewOutcome {
    None,
    FocusWindow { window_id: u64, workspace_id: u8 },
    CloseWindow { window_id: u64 },
    SwitchWorkspace { workspace_id: u8 },
    Dismiss,
}

/// Complete Overview state machine owned by `FurrytiesCompositorState`.
#[derive(Debug, Clone)]
pub struct OverviewState {
    pub active: bool,
    pub scope: OverviewScope,
    pub config: OverviewLayoutConfig,
    pub slots: Vec<OverviewSlot>,
    pub workspace_pills: Vec<WorkspacePillSlot>,
    pub selected_window: Option<u64>,
    pub hovered_window: Option<u64>,
    pub open_progress: Spring1D,
}

impl Default for OverviewState {
    fn default() -> Self {
        Self::new(OverviewLayoutConfig::default())
    }
}

impl OverviewState {
    pub fn new(config: OverviewLayoutConfig) -> Self {
        Self {
            active: false,
            scope: OverviewScope::AllWorkspaces,
            config,
            slots: Vec::new(),
            workspace_pills: Vec::new(),
            selected_window: None,
            hovered_window: None,
            open_progress: Spring1D::new(0.0, SpringConfig::FLUID),
        }
    }

    /// Opens the Overview overlay and computes animated thumbnail targets for `windows`.
    pub fn open(
        &mut self,
        viewport: Rect,
        active_workspace: u8,
        focused_window: Option<u64>,
        windows: &[XdgWindow],
        scope: OverviewScope,
    ) {
        self.active = true;
        self.scope = scope;
        self.open_progress.set_target(1.0);
        self.hovered_window = None;
        self.rebuild_layout(viewport, active_workspace, windows);
        self.selected_window = focused_window
            .filter(|id| self.slots.iter().any(|s| s.window_id == *id))
            .or_else(|| self.slots.first().map(|s| s.window_id));
    }

    /// Closes the Overview overlay and animates slots back toward their source geometry.
    pub fn close(&mut self) {
        self.active = false;
        self.hovered_window = None;
        self.open_progress.set_target(0.0);
        for slot in &mut self.slots {
            slot.set_target_rect(slot.source_rect, slot.grid_row, slot.grid_col);
            slot.hover_scale.set_target(1.0);
        }
    }

    /// Recomputes workspace strip pills and aspect-preserving thumbnail grid rects.
    pub fn rebuild_layout(&mut self, viewport: Rect, active_workspace: u8, windows: &[XdgWindow]) {
        self.workspace_pills =
            compute_workspace_pills(viewport, active_workspace, windows, &self.config);

        let filtered: Vec<&XdgWindow> = windows
            .iter()
            .filter(|w| match self.scope {
                OverviewScope::Workspace(ws) => w.workspace_id == ws,
                OverviewScope::AllWorkspaces => true,
            })
            .collect();

        let grid_area = Rect::new(
            viewport.x + self.config.outer_padding,
            viewport.y + self.config.outer_padding + self.config.workspace_strip_height + 16.0,
            (viewport.width - 2.0 * self.config.outer_padding).max(64.0),
            (viewport.height
                - 2.0 * self.config.outer_padding
                - self.config.workspace_strip_height
                - 16.0)
                .max(64.0),
        );

        let targets = compute_overview_grid(grid_area, &filtered, self.config.cell_gap);
        let mut next_slots = Vec::with_capacity(filtered.len());

        for (win, (row, col, rect)) in filtered.into_iter().zip(targets.into_iter()) {
            if let Some(existing) = self.slots.iter().find(|s| s.window_id == win.id).cloned() {
                let mut updated = existing;
                updated.workspace_id = win.workspace_id;
                updated.title = win.title.clone();
                updated.source_rect = win.geometry.current();
                updated.set_target_rect(rect, row, col);
                next_slots.push(updated);
            } else {
                next_slots.push(OverviewSlot::new(win, rect, row, col));
            }
        }
        self.slots = next_slots;

        if let Some(sel) = self.selected_window {
            if !self.slots.iter().any(|s| s.window_id == sel) {
                self.selected_window = self.slots.first().map(|s| s.window_id);
            }
        } else {
            self.selected_window = self.slots.first().map(|s| s.window_id);
        }
    }

    /// Advances all Overview spring animations. Returns `true` if another frame is needed.
    pub fn step(&mut self, dt: f32) -> bool {
        self.open_progress.step(dt);
        let mut busy = !self.open_progress.is_at_rest();
        for slot in &mut self.slots {
            let highlighted = self.hovered_window == Some(slot.window_id)
                || self.selected_window == Some(slot.window_id);
            slot.hover_scale.set_target(if self.active && highlighted {
                self.config.hover_scale_boost
            } else {
                1.0
            });
            if slot.step(dt) {
                busy = true;
            }
        }
        busy
    }

    /// Moves keyboard selection across the 2D Overview grid in `dir`.
    pub fn navigate(&mut self, dir: Direction) -> Option<u64> {
        if self.slots.is_empty() {
            return None;
        }
        let Some(cur_id) = self.selected_window else {
            let first = self.slots[0].window_id;
            self.selected_window = Some(first);
            return Some(first);
        };
        let Some(cur) = self.slots.iter().find(|s| s.window_id == cur_id) else {
            let first = self.slots[0].window_id;
            self.selected_window = Some(first);
            return Some(first);
        };
        let cur_center = cur.target_rect.center();

        let best = self
            .slots
            .iter()
            .filter(|s| s.window_id != cur_id)
            .filter(|s| {
                let c = s.target_rect.center();
                match dir {
                    Direction::Left => c.x < cur_center.x - 1.0,
                    Direction::Right => c.x > cur_center.x + 1.0,
                    Direction::Up => c.y < cur_center.y - 1.0,
                    Direction::Down => c.y > cur_center.y + 1.0,
                }
            })
            .min_by(|a, b| {
                let da = directional_score(cur_center, a.target_rect.center(), dir);
                let db = directional_score(cur_center, b.target_rect.center(), dir);
                da.total_cmp(&db)
            })
            .map(|s| s.window_id);

        if let Some(next_id) = best {
            self.selected_window = Some(next_id);
            return Some(next_id);
        }
        self.selected_window
    }

    /// Activates the currently keyboard-selected window and closes Overview.
    pub fn activate_selected(&mut self) -> OverviewOutcome {
        let Some(sel_id) = self.selected_window else {
            self.close();
            return OverviewOutcome::Dismiss;
        };
        if let Some(slot) = self.slots.iter().find(|s| s.window_id == sel_id) {
            let out = OverviewOutcome::FocusWindow {
                window_id: slot.window_id,
                workspace_id: slot.workspace_id,
            };
            self.close();
            return out;
        }
        self.close();
        OverviewOutcome::Dismiss
    }

    /// Updates pointer hover state and returns the hovered window ID if any.
    pub fn handle_pointer_move(&mut self, point: Vec2) -> Option<u64> {
        if !self.active {
            return None;
        }
        self.hovered_window = self
            .slots
            .iter()
            .find(|s| s.current_rect().contains(point))
            .map(|s| s.window_id);
        if let Some(id) = self.hovered_window {
            self.selected_window = Some(id);
        }
        self.hovered_window
    }

    /// Processes a primary pointer click inside Overview (close badge, thumbnail, workspace pill, or empty backdrop).
    pub fn handle_pointer_click(&mut self, point: Vec2) -> OverviewOutcome {
        if !self.active {
            return OverviewOutcome::None;
        }
        for pill in &self.workspace_pills {
            if pill.rect.contains(point) {
                return OverviewOutcome::SwitchWorkspace {
                    workspace_id: pill.workspace_id,
                };
            }
        }
        for slot in &self.slots {
            if slot
                .close_button_rect(self.config.close_button_size)
                .contains(point)
            {
                return OverviewOutcome::CloseWindow {
                    window_id: slot.window_id,
                };
            }
        }
        if let Some(slot) = self.slots.iter().find(|s| s.current_rect().contains(point)) {
            let out = OverviewOutcome::FocusWindow {
                window_id: slot.window_id,
                workspace_id: slot.workspace_id,
            };
            self.close();
            return out;
        }
        self.close();
        OverviewOutcome::Dismiss
    }
}

fn directional_score(origin: Vec2, candidate: Vec2, dir: Direction) -> f32 {
    let dx = (candidate.x - origin.x).abs();
    let dy = (candidate.y - origin.y).abs();
    match dir {
        Direction::Left | Direction::Right => dx + dy * 2.5,
        Direction::Up | Direction::Down => dy + dx * 2.5,
    }
}

fn compute_workspace_pills(
    viewport: Rect,
    active_workspace: u8,
    windows: &[XdgWindow],
    cfg: &OverviewLayoutConfig,
) -> Vec<WorkspacePillSlot> {
    let mut visible_ws: Vec<(u8, usize)> = (1..=9u8)
        .filter_map(|ws| {
            let count = windows.iter().filter(|w| w.workspace_id == ws).count();
            if count > 0 || ws == active_workspace {
                Some((ws, count))
            } else {
                None
            }
        })
        .collect();
    if visible_ws.is_empty() {
        visible_ws.push((active_workspace.clamp(1, 9), 0));
    }

    let pill_w = 88.0;
    let pill_h = cfg.workspace_strip_height.min(36.0);
    let pill_gap = 10.0;
    let total_w =
        visible_ws.len() as f32 * pill_w + (visible_ws.len().saturating_sub(1) as f32) * pill_gap;
    let start_x = viewport.x + (viewport.width - total_w).max(0.0) * 0.5;
    let y = viewport.y + cfg.outer_padding + (cfg.workspace_strip_height - pill_h) * 0.5;

    visible_ws
        .into_iter()
        .enumerate()
        .map(|(idx, (ws, count))| WorkspacePillSlot {
            workspace_id: ws,
            window_count: count,
            active: ws == active_workspace,
            rect: Rect::new(start_x + idx as f32 * (pill_w + pill_gap), y, pill_w, pill_h),
        })
        .collect()
}

/// Computes an optimal non-overlapping, centered, aspect-ratio-preserving thumbnail grid
/// inside `bounds` for `windows`. Returns `(row, col, rect)` tuples in matching order.
pub fn compute_overview_grid(
    bounds: Rect,
    windows: &[&XdgWindow],
    gap: f32,
) -> Vec<(usize, usize, Rect)> {
    let count = windows.len();
    if count == 0 {
        return Vec::new();
    }

    let mut best_cols = 1usize;
    let mut best_area = -1.0f32;
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let cell_w = ((bounds.width - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(1.0);
        let cell_h = ((bounds.height - gap * (rows.saturating_sub(1) as f32)) / rows as f32).max(1.0);
        let mut total_fitted_area = 0.0f32;
        for w in windows {
            let src = w.geometry.current();
            let aspect = (src.width.max(1.0) / src.height.max(1.0)).clamp(0.4, 3.0);
            let fitted = fit_aspect_in_cell(Rect::new(0.0, 0.0, cell_w, cell_h), aspect);
            total_fitted_area += fitted.width * fitted.height;
        }
        if total_fitted_area > best_area {
            best_area = total_fitted_area;
            best_cols = cols;
        }
    }

    let rows = count.div_ceil(best_cols);
    let cell_w = ((bounds.width - gap * (best_cols.saturating_sub(1) as f32)) / best_cols as f32).max(1.0);
    let cell_h = ((bounds.height - gap * (rows.saturating_sub(1) as f32)) / rows as f32).max(1.0);

    let mut result = Vec::with_capacity(count);
    for (idx, w) in windows.iter().enumerate() {
        let row = idx / best_cols;
        let col = idx % best_cols;
        let items_in_row = if row + 1 == rows {
            count - row * best_cols
        } else {
            best_cols
        };
        let row_width = items_in_row as f32 * cell_w + (items_in_row.saturating_sub(1) as f32) * gap;
        let row_offset_x = bounds.x + (bounds.width - row_width).max(0.0) * 0.5;
        let cell_x = row_offset_x + col as f32 * (cell_w + gap);
        let cell_y = bounds.y + row as f32 * (cell_h + gap);

        let src = w.geometry.current();
        let aspect = (src.width.max(1.0) / src.height.max(1.0)).clamp(0.4, 3.0);
        let fitted = fit_aspect_in_cell(Rect::new(cell_x, cell_y, cell_w, cell_h), aspect);
        result.push((row, col, fitted));
    }

    result
}

fn fit_aspect_in_cell(cell: Rect, aspect: f32) -> Rect {
    let cell_aspect = cell.width / cell.height.max(1.0);
    let (w, h) = if aspect > cell_aspect {
        let w = cell.width;
        (w, (w / aspect).min(cell.height))
    } else {
        let h = cell.height;
        ((h * aspect).min(cell.width), h)
    };
    Rect::new(
        cell.x + (cell.width - w) * 0.5,
        cell.y + (cell.height - h) * 0.5,
        w.max(1.0),
        h.max(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_window(id: u64, ws: u8, w: f32, h: f32) -> XdgWindow {
        XdgWindow::new(
            id,
            format!("app-{id}"),
            format!("Window {id}"),
            ws,
            Rect::new(0.0, 0.0, w, h),
        )
    }

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        let eps = 0.5;
        a.x + eps < b.x + b.width
            && a.x + a.width > b.x + eps
            && a.y + eps < b.y + b.height
            && a.y + a.height > b.y + eps
    }

    #[test]
    fn grid_layout_is_non_overlapping_and_preserves_aspect_ratios() {
        let viewport = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let wins = vec![
            make_window(1, 1, 1600.0, 900.0),
            make_window(2, 1, 800.0, 1000.0),
            make_window(3, 2, 1280.0, 720.0),
            make_window(4, 2, 1000.0, 1000.0),
            make_window(5, 3, 1920.0, 1080.0),
        ];

        let mut ov = OverviewState::default();
        ov.open(viewport, 1, Some(1), &wins, OverviewScope::AllWorkspaces);
        assert_eq!(ov.slots.len(), 5);
        assert_eq!(ov.workspace_pills.len(), 3);

        for (i, a) in ov.slots.iter().enumerate() {
            assert!(a.target_rect.x >= viewport.x);
            assert!(a.target_rect.y >= viewport.y);
            assert!(a.target_rect.x + a.target_rect.width <= viewport.width + 0.5);
            assert!(a.target_rect.y + a.target_rect.height <= viewport.height + 0.5);

            let orig = wins[i].geometry.current();
            let orig_aspect = orig.width / orig.height;
            let slot_aspect = a.target_rect.width / a.target_rect.height;
            assert!((orig_aspect - slot_aspect).abs() < 0.05);

            for b in ov.slots.iter().skip(i + 1) {
                assert!(
                    !rects_overlap(a.target_rect, b.target_rect),
                    "slots {} and {} overlapped",
                    a.window_id,
                    b.window_id
                );
            }
        }
    }

    #[test]
    fn keyboard_navigation_and_pointer_hit_testing_work() {
        let viewport = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let wins = vec![
            make_window(10, 1, 1280.0, 720.0),
            make_window(11, 1, 1280.0, 720.0),
            make_window(12, 2, 1280.0, 720.0),
            make_window(13, 2, 1280.0, 720.0),
        ];

        let mut ov = OverviewState::default();
        ov.open(viewport, 1, Some(10), &wins, OverviewScope::AllWorkspaces);
        for _ in 0..180 {
            ov.step(1.0 / 60.0);
        }

        assert_eq!(ov.navigate(Direction::Right), Some(11));
        assert_eq!(ov.navigate(Direction::Down), Some(13));
        assert_eq!(ov.navigate(Direction::Left), Some(12));

        let close_center = ov.slots[0]
            .close_button_rect(ov.config.close_button_size)
            .center();
        assert_eq!(
            ov.handle_pointer_click(close_center),
            OverviewOutcome::CloseWindow { window_id: 10 }
        );

        let slot2_center = ov.slots[2].current_rect().center();
        assert_eq!(
            ov.handle_pointer_click(slot2_center),
            OverviewOutcome::FocusWindow {
                window_id: 12,
                workspace_id: 2,
            }
        );
        assert!(!ov.active);
    }
}
