//! Animated Liquid Glass tab bar with spring-sliding active indicator,
//! closeable / pinned / dirty tabs, drag-reorder, and horizontal overflow scroll.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Single tab entry managed by [`TabBar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabItem {
    pub id: u64,
    pub title: String,
    pub icon: Option<String>,
    pub closeable: bool,
    pub pinned: bool,
    pub dirty: bool,
}

impl TabItem {
    pub fn new(id: u64, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            icon: None,
            closeable: true,
            pinned: false,
            dirty: false,
        }
    }
}

/// Action emitted by interacting with [`TabBar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabBarEvent {
    Selected(u64),
    Closed(u64),
    Reordered { from: usize, to: usize },
    NewTabRequested,
}

/// Stateful animated tab strip used by `furryties-term`, `furryties-files`, and `furryties-code`.
#[derive(Debug, Clone)]
pub struct TabBar {
    pub id: u64,
    pub tabs: Vec<TabItem>,
    pub active_index: usize,
    pub hovered_index: Option<usize>,
    pub tab_min_width: f32,
    pub tab_max_width: f32,
    pub scroll_x: f32,
    indicator_x: Spring1D,
    indicator_w: Spring1D,
}

impl TabBar {
    pub fn new(id: u64, tabs: Vec<TabItem>) -> Self {
        Self {
            id,
            tabs,
            active_index: 0,
            hovered_index: None,
            tab_min_width: 112.0,
            tab_max_width: 220.0,
            scroll_x: 0.0,
            indicator_x: Spring1D::new(0.0, SpringConfig::SNAPPY),
            indicator_w: Spring1D::new(140.0, SpringConfig::SNAPPY),
        }
    }

    pub fn active_tab(&self) -> Option<&TabItem> {
        self.tabs.get(self.active_index)
    }

    pub fn push_tab(&mut self, tab: TabItem, focus: bool) {
        self.tabs.push(tab);
        if focus {
            self.active_index = self.tabs.len() - 1;
        }
    }

    pub fn select(&mut self, index: usize) -> Option<TabBarEvent> {
        if index < self.tabs.len() {
            self.active_index = index;
            return Some(TabBarEvent::Selected(self.tabs[index].id));
        }
        None
    }

    pub fn close_tab(&mut self, index: usize) -> Option<TabBarEvent> {
        if index >= self.tabs.len() || !self.tabs[index].closeable || self.tabs[index].pinned {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active_index = 0;
        } else if self.active_index >= self.tabs.len() {
            self.active_index = self.tabs.len() - 1;
        }
        Some(TabBarEvent::Closed(removed.id))
    }

    pub fn reorder(&mut self, from: usize, to: usize) -> Option<TabBarEvent> {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return None;
        }
        // Keep pinned tabs strictly grouped at the start.
        if self.tabs[from].pinned != self.tabs[to].pinned {
            return None;
        }
        let item = self.tabs.remove(from);
        self.tabs.insert(to, item);
        if self.active_index == from {
            self.active_index = to;
        } else if from < self.active_index && to >= self.active_index {
            self.active_index -= 1;
        } else if from > self.active_index && to <= self.active_index {
            self.active_index += 1;
        }
        Some(TabBarEvent::Reordered { from, to })
    }

    /// Computes individual tab screen rectangles within `bar_rect`.
    pub fn layout_tabs(&self, bar_rect: Rect) -> Vec<Rect> {
        if self.tabs.is_empty() {
            return Vec::new();
        }
        let gap = 4.0;
        let pad = 6.0;
        let usable_w = (bar_rect.width - pad * 2.0).max(40.0);
        let pinned_count = self.tabs.iter().filter(|t| t.pinned).count();
        let regular_count = self.tabs.len() - pinned_count;
        let pinned_w = 48.0;
        let reserved_pinned = pinned_count as f32 * (pinned_w + gap);
        let regular_w = if regular_count > 0 {
            ((usable_w - reserved_pinned - gap * regular_count.saturating_sub(1) as f32)
                / regular_count as f32)
                .clamp(self.tab_min_width, self.tab_max_width)
        } else {
            self.tab_min_width
        };

        let mut x = bar_rect.x + pad - self.scroll_x;
        let mut rects = Vec::with_capacity(self.tabs.len());
        for tab in &self.tabs {
            let w = if tab.pinned { pinned_w } else { regular_w };
            rects.push(Rect::new(x, bar_rect.y + 4.0, w, (bar_rect.height - 8.0).max(20.0)));
            x += w + gap;
        }
        rects
    }

    /// Handles a click at `pos` inside `bar_rect`, distinguishing tab selection vs close button.
    pub fn click(&mut self, pos: Vec2, bar_rect: Rect) -> Option<TabBarEvent> {
        let rects = self.layout_tabs(bar_rect);
        for (idx, r) in rects.into_iter().enumerate() {
            if r.contains(pos) {
                if self.tabs[idx].closeable && !self.tabs[idx].pinned {
                    let close_box = Rect::new(r.x + r.width - 24.0, r.y + 4.0, 20.0, r.height - 8.0);
                    if close_box.contains(pos) {
                        return self.close_tab(idx);
                    }
                }
                return self.select(idx);
            }
        }
        None
    }

    pub fn sync_indicator(&mut self, bar_rect: Rect) {
        let rects = self.layout_tabs(bar_rect);
        if let Some(active_rect) = rects.get(self.active_index) {
            self.indicator_x.set_target(active_rect.x);
            self.indicator_w.set_target(active_rect.width);
        }
    }
}

impl StatefulWidget for TabBar {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.indicator_x.step(dt);
        self.indicator_w.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, CornerRadii::uniform(10.0), ctx.theme.glass, z);
        let rects = self.layout_tabs(rect);

        for (idx, r) in rects.iter().enumerate() {
            let is_active = idx == self.active_index;
            let is_hovered = self.hovered_index == Some(idx);
            let bg = if is_active {
                ColorRGBA::from_hex(&ctx.theme.surface_container, 0.85)
            } else if is_hovered {
                ColorRGBA::from_hex(&ctx.theme.primary_container, 0.35)
            } else {
                ColorRGBA::from_hex(&ctx.theme.surface, 0.25)
            };
            batch.push_quad(*r, CornerRadii::uniform(8.0), bg, 0.0, z + 0.1);

            // Unsaved / dirty indicator dot
            if self.tabs[idx].dirty {
                let dot = Rect::new(r.x + 8.0, r.y + r.height * 0.5 - 3.0, 6.0, 6.0);
                batch.push_quad(
                    dot,
                    CornerRadii::PILL,
                    ColorRGBA::from_hex(&ctx.theme.tertiary, 1.0),
                    0.0,
                    z + 0.2,
                );
            }
        }

        // Spring-animated active underline pill
        if !self.tabs.is_empty() {
            let pill = Rect::new(
                self.indicator_x.value + 10.0,
                rect.y + rect.height - 4.0,
                (self.indicator_w.value - 20.0).max(16.0),
                2.5,
            );
            batch.push_quad(
                pill,
                CornerRadii::PILL,
                ColorRGBA::from_hex(&ctx.theme.primary, 1.0),
                0.0,
                z + 0.25,
            );
        }
    }
}
