//! High-performance virtualized list & table viewport engine.
//!
//! Supports both uniform-height and variable-height lists up to 100,000+ rows in
//! `O(log N)` scroll-offset lookup using prefix-sum binary search, overscan
//! buffering, critically-damped inertial scroll physics, and keyboard selection.

use crate::math::Rect;
use std::collections::BTreeSet;

/// A single visible item slice emitted by [`VirtualListState::visible_items`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisibleRow {
    pub index: usize,
    pub y_offset: f32,
    pub height: f32,
    pub screen_rect: Rect,
    pub selected: bool,
    pub focused: bool,
}

/// Alignment preference when programmatically scrolling to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlign {
    Nearest,
    Top,
    Center,
    Bottom,
}

/// Virtualized list controller supporting variable row heights, inertial scroll,
/// multi-selection, and overscan windowing.
#[derive(Debug, Clone)]
pub struct VirtualListState {
    row_heights: Vec<f32>,
    /// Prefix sums of row heights (`prefix[i] = sum(row_heights[0..i])`, len = N + 1).
    prefix: Vec<f32>,
    pub scroll_y: f32,
    pub scroll_velocity: f32,
    pub viewport_height: f32,
    pub overscan_rows: usize,
    pub focused_index: Option<usize>,
    pub selected: BTreeSet<usize>,
    selection_anchor: Option<usize>,
}

impl VirtualListState {
    /// Creates a virtual list with `count` rows of uniform `default_height`.
    pub fn uniform(count: usize, default_height: f32, viewport_height: f32) -> Self {
        let h = default_height.max(1.0);
        let row_heights = vec![h; count];
        let mut s = Self {
            row_heights,
            prefix: Vec::with_capacity(count + 1),
            scroll_y: 0.0,
            scroll_velocity: 0.0,
            viewport_height: viewport_height.max(1.0),
            overscan_rows: 3,
            focused_index: if count > 0 { Some(0) } else { None },
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        s.rebuild_prefix();
        s
    }

    /// Creates a virtual list with explicit per-row heights.
    pub fn variable(heights: Vec<f32>, viewport_height: f32) -> Self {
        let row_heights: Vec<f32> = heights.into_iter().map(|h| h.max(1.0)).collect();
        let count = row_heights.len();
        let mut s = Self {
            row_heights,
            prefix: Vec::with_capacity(count + 1),
            scroll_y: 0.0,
            scroll_velocity: 0.0,
            viewport_height: viewport_height.max(1.0),
            overscan_rows: 3,
            focused_index: if count > 0 { Some(0) } else { None },
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        s.rebuild_prefix();
        s
    }

    pub fn len(&self) -> usize {
        self.row_heights.len()
    }

    pub fn is_empty(&self) -> bool {
        self.row_heights.is_empty()
    }

    pub fn total_content_height(&self) -> f32 {
        *self.prefix.last().unwrap_or(&0.0)
    }

    pub fn max_scroll_y(&self) -> f32 {
        (self.total_content_height() - self.viewport_height).max(0.0)
    }

    /// Updates a single row's height and refreshes prefix sums from `index` onward.
    pub fn set_row_height(&mut self, index: usize, height: f32) {
        if index >= self.row_heights.len() {
            return;
        }
        let clamped = height.max(1.0);
        let delta = clamped - self.row_heights[index];
        if delta.abs() <= 1e-4 {
            return;
        }
        self.row_heights[index] = clamped;
        for p in &mut self.prefix[index + 1..] {
            *p += delta;
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    /// Replaces the item count with uniform height, clamping scroll & selection safely.
    pub fn reset_uniform(&mut self, count: usize, row_height: f32) {
        self.row_heights = vec![row_height.max(1.0); count];
        self.rebuild_prefix();
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        self.selected.retain(|&idx| idx < count);
        self.focused_index = self.focused_index.and_then(|i| {
            if count == 0 {
                None
            } else {
                Some(i.min(count - 1))
            }
        });
    }

    /// Applies mouse wheel / trackpad scroll delta (positive = scroll down).
    pub fn scroll_by(&mut self, delta_y: f32) {
        self.scroll_y = (self.scroll_y + delta_y).clamp(0.0, self.max_scroll_y());
    }

    /// Injects inertial fling velocity (pixels/second).
    pub fn fling(&mut self, velocity_y: f32) {
        self.scroll_velocity = velocity_y;
    }

    /// Advances inertial scroll decay by `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        if dt <= 0.0 || self.scroll_velocity.abs() < 1.0 {
            self.scroll_velocity = 0.0;
            return;
        }
        self.scroll_by(self.scroll_velocity * dt);
        // Exponential friction decay (feels crisp on 120Hz+ displays)
        let decay = (-7.5 * dt).exp();
        self.scroll_velocity *= decay;
        if self.scroll_y <= 0.0 || self.scroll_y >= self.max_scroll_y() {
            self.scroll_velocity = 0.0;
        }
    }

    /// O(log N) binary search finding the first row overlapping `y_offset`.
    pub fn row_at_offset(&self, y_offset: f32) -> Option<usize> {
        if self.row_heights.is_empty() {
            return None;
        }
        let target = y_offset.clamp(0.0, (self.total_content_height() - 0.01).max(0.0));
        let idx = self
            .prefix
            .partition_point(|&sum| sum <= target)
            .saturating_sub(1);
        Some(idx.min(self.row_heights.len() - 1))
    }

    /// Scrolls the viewport so `index` is visible according to `align`.
    pub fn scroll_to_index(&mut self, index: usize, align: ScrollAlign) {
        if index >= self.row_heights.len() {
            return;
        }
        let top = self.prefix[index];
        let bottom = self.prefix[index + 1];
        let target = match align {
            ScrollAlign::Top => top,
            ScrollAlign::Bottom => bottom - self.viewport_height,
            ScrollAlign::Center => top - (self.viewport_height - (bottom - top)) * 0.5,
            ScrollAlign::Nearest => {
                if top < self.scroll_y {
                    top
                } else if bottom > self.scroll_y + self.viewport_height {
                    bottom - self.viewport_height
                } else {
                    self.scroll_y
                }
            }
        };
        self.scroll_y = target.clamp(0.0, self.max_scroll_y());
        self.scroll_velocity = 0.0;
    }

    /// Moves keyboard focus by signed `delta` rows, optionally extending selection with `shift`.
    pub fn move_focus(&mut self, delta: isize, extend_selection: bool) {
        if self.row_heights.is_empty() {
            return;
        }
        let cur = self.focused_index.unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (self.row_heights.len() - 1) as isize) as usize;
        self.focused_index = Some(next);

        if extend_selection {
            let anchor = self.selection_anchor.unwrap_or(cur as usize);
            self.selection_anchor = Some(anchor);
            self.selected.clear();
            let (lo, hi) = if anchor <= next {
                (anchor, next)
            } else {
                (next, anchor)
            };
            for i in lo..=hi {
                self.selected.insert(i);
            }
        } else {
            self.selected.clear();
            self.selected.insert(next);
            self.selection_anchor = Some(next);
        }

        self.scroll_to_index(next, ScrollAlign::Nearest);
    }

    /// Toggles selection of `index` (Ctrl+click semantics).
    pub fn toggle_select(&mut self, index: usize) {
        if index >= self.row_heights.len() {
            return;
        }
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
        self.focused_index = Some(index);
        self.selection_anchor = Some(index);
    }

    /// Projects only the visible rows (plus overscan) into screen coordinates inside `viewport`.
    pub fn visible_items(&self, viewport: Rect) -> Vec<VisibleRow> {
        if self.row_heights.is_empty() || viewport.height <= 0.0 {
            return Vec::new();
        }
        let first_vis = self.row_at_offset(self.scroll_y).unwrap_or(0);
        let last_vis = self
            .row_at_offset(self.scroll_y + viewport.height)
            .unwrap_or(self.row_heights.len() - 1);

        let start = first_vis.saturating_sub(self.overscan_rows);
        let end = (last_vis + self.overscan_rows).min(self.row_heights.len() - 1);

        let mut rows = Vec::with_capacity(end - start + 1);
        for idx in start..=end {
            let y_off = self.prefix[idx];
            let h = self.row_heights[idx];
            let screen_y = viewport.y + (y_off - self.scroll_y);
            rows.push(VisibleRow {
                index: idx,
                y_offset: y_off,
                height: h,
                screen_rect: Rect::new(viewport.x, screen_y, viewport.width, h),
                selected: self.selected.contains(&idx),
                focused: self.focused_index == Some(idx),
            });
        }
        rows
    }

    /// Returns scrollbar thumb `(y_ratio, height_ratio)` in `0.0..=1.0` for rendering.
    pub fn scrollbar_metrics(&self) -> (f32, f32) {
        let total = self.total_content_height();
        if total <= self.viewport_height || total <= 0.0 {
            return (0.0, 1.0);
        }
        let thumb_ratio = (self.viewport_height / total).clamp(0.05, 1.0);
        let max_scroll = self.max_scroll_y().max(1.0);
        let pos_ratio = (self.scroll_y / max_scroll) * (1.0 - thumb_ratio);
        (pos_ratio, thumb_ratio)
    }

    fn rebuild_prefix(&mut self) {
        self.prefix.clear();
        self.prefix.push(0.0);
        let mut sum = 0.0f32;
        for &h in &self.row_heights {
            sum += h;
            self.prefix.push(sum);
        }
    }
}
