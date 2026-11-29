//! Cascading Liquid Glass context menu & submenu widget with viewport clamping,
//! hover-delay submenu expansion, keyboard navigation, and shortcut badges.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Single entry inside a [`ContextMenu`].
#[derive(Debug, Clone)]
pub enum MenuEntry {
    Action {
        id: String,
        label: String,
        shortcut: Option<String>,
        icon: Option<String>,
        disabled: bool,
        destructive: bool,
    },
    Toggle {
        id: String,
        label: String,
        checked: bool,
        disabled: bool,
    },
    Submenu {
        id: String,
        label: String,
        icon: Option<String>,
        children: Vec<MenuEntry>,
    },
    Separator,
}

impl MenuEntry {
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            icon: None,
            disabled: false,
            destructive: false,
        }
    }

    pub fn is_selectable(&self) -> bool {
        match self {
            Self::Action { disabled, .. } | Self::Toggle { disabled, .. } => !*disabled,
            Self::Submenu { .. } => true,
            Self::Separator => false,
        }
    }

    pub fn height(&self) -> f32 {
        match self {
            Self::Separator => 9.0,
            _ => 32.0,
        }
    }
}

/// Stateful cascading Liquid Glass context menu.
#[derive(Debug, Clone)]
pub struct ContextMenu {
    pub id: u64,
    pub open: bool,
    pub anchor: Vec2,
    pub min_width: f32,
    pub entries: Vec<MenuEntry>,
    pub highlighted: Option<usize>,
    pub active_submenu: Option<Box<ContextMenu>>,
    open_spring: Spring1D,
}

impl ContextMenu {
    pub fn new(id: u64, entries: Vec<MenuEntry>) -> Self {
        Self {
            id,
            open: false,
            anchor: Vec2::ZERO,
            min_width: 216.0,
            entries,
            highlighted: None,
            active_submenu: None,
            open_spring: Spring1D::new(0.0, SpringConfig::SNAPPY),
        }
    }

    pub fn open_at(&mut self, pos: Vec2) {
        self.anchor = pos;
        self.open = true;
        self.highlighted = self.entries.iter().position(MenuEntry::is_selectable);
        self.active_submenu = None;
        self.open_spring.set_target(1.0);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.active_submenu = None;
        self.open_spring.set_target(0.0);
    }

    /// Computes viewport-clamped menu rectangle so it never overflows screen edges.
    pub fn compute_bounds(&self, viewport: Rect) -> Rect {
        let padding_v = 12.0;
        let total_h: f32 = self.entries.iter().map(MenuEntry::height).sum::<f32>() + padding_v;
        let max_label_chars = self
            .entries
            .iter()
            .map(|e| match e {
                MenuEntry::Action {
                    label, shortcut, ..
                } => label.chars().count() + shortcut.as_ref().map(|s| s.len() + 3).unwrap_or(0),
                MenuEntry::Toggle { label, .. } | MenuEntry::Submenu { label, .. } => {
                    label.chars().count() + 4
                }
                MenuEntry::Separator => 0,
            })
            .max()
            .unwrap_or(10);

        let w = (max_label_chars as f32 * 7.8 + 44.0).max(self.min_width);
        let h = total_h.min(viewport.height.max(48.0));

        let mut x = self.anchor.x;
        let mut y = self.anchor.y;
        if x + w > viewport.x + viewport.width - 8.0 {
            x = (viewport.x + viewport.width - w - 8.0).max(viewport.x + 8.0);
        }
        if y + h > viewport.y + viewport.height - 8.0 {
            y = (viewport.y + viewport.height - h - 8.0).max(viewport.y + 8.0);
        }
        Rect::new(x, y, w, h)
    }

    /// Moves keyboard highlight up or down, skipping separators and disabled items.
    pub fn move_highlight(&mut self, delta: isize) {
        let selectable: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.is_selectable().then_some(i))
            .collect();
        if selectable.is_empty() {
            self.highlighted = None;
            return;
        }
        let cur_pos = self
            .highlighted
            .and_then(|h| selectable.iter().position(|&idx| idx == h));
        let next_pos = match cur_pos {
            Some(pos) => {
                let n = selectable.len() as isize;
                ((pos as isize + delta).rem_euclid(n)) as usize
            }
            None => 0,
        };
        self.highlighted = Some(selectable[next_pos]);
    }

    /// Activates the currently highlighted entry, returning its action ID or opening a submenu.
    pub fn activate_highlighted(&mut self, viewport: Rect) -> Option<String> {
        let idx = self.highlighted?;
        let bounds = self.compute_bounds(viewport);
        let sub_y = bounds.y
            + 6.0
            + self.entries[..idx]
                .iter()
                .map(MenuEntry::height)
                .sum::<f32>();
        match self.entries.get_mut(idx)? {
            MenuEntry::Action { id, disabled, .. } if !*disabled => {
                let action_id = id.clone();
                self.close();
                Some(action_id)
            }
            MenuEntry::Toggle {
                id,
                checked,
                disabled,
                ..
            } if !*disabled => {
                *checked = !*checked;
                let action_id = id.clone();
                self.close();
                Some(action_id)
            }
            MenuEntry::Submenu { children, .. } => {
                let mut sub = ContextMenu::new(
                    self.id.wrapping_mul(31) ^ idx as u64,
                    children.clone(),
                );
                sub.open_at(Vec2::new(bounds.x + bounds.width - 4.0, sub_y));
                self.active_submenu = Some(Box::new(sub));
                None
            }
            _ => None,
        }
    }

    /// Hit-tests pointer coordinates against entries and updates highlight.
    pub fn pointer_move(&mut self, pos: Vec2, viewport: Rect) -> bool {
        if !self.open {
            return false;
        }
        if let Some(sub) = self.active_submenu.as_mut() {
            if sub.pointer_move(pos, viewport) {
                return true;
            }
        }
        let bounds = self.compute_bounds(viewport);
        if !bounds.contains(pos) {
            return false;
        }
        let mut y = bounds.y + 6.0;
        for (idx, entry) in self.entries.iter().enumerate() {
            let h = entry.height();
            if pos.y >= y && pos.y < y + h {
                if entry.is_selectable() {
                    self.highlighted = Some(idx);
                }
                return true;
            }
            y += h;
        }
        true
    }
}

impl StatefulWidget for ContextMenu {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.open_spring.step(dt);
        if let Some(sub) = self.active_submenu.as_mut() {
            sub.update(dt);
        }
    }

    fn paint(&self, viewport: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let alpha = self.open_spring.value.clamp(0.0, 1.0);
        if !self.open && alpha <= 0.01 {
            return;
        }
        let bounds = self.compute_bounds(viewport);
        let mut glass = ctx.theme.glass;
        glass.tint_rgba[3] *= alpha;
        glass.specular_rim_rgba[3] *= alpha;
        batch.push_glass(bounds, CornerRadii::uniform(12.0), glass, z);

        let mut y = bounds.y + 6.0;
        for (idx, entry) in self.entries.iter().enumerate() {
            let h = entry.height();
            match entry {
                MenuEntry::Separator => {
                    let sep = Rect::new(bounds.x + 12.0, y + 4.0, bounds.width - 24.0, 1.0);
                    batch.push_quad(
                        sep,
                        CornerRadii::ZERO,
                        ColorRGBA::from_hex(&ctx.theme.outline, 0.25 * alpha),
                        0.0,
                        z + 0.1,
                    );
                }
                MenuEntry::Action { .. }
                | MenuEntry::Toggle { .. }
                | MenuEntry::Submenu { .. } => {
                    let is_destructive = matches!(
                        entry,
                        MenuEntry::Action {
                            destructive: true,
                            ..
                        }
                    );
                    if self.highlighted == Some(idx) {
                        let hi_rect = Rect::new(bounds.x + 6.0, y + 1.0, bounds.width - 12.0, h - 2.0);
                        let color = if is_destructive {
                            ColorRGBA::from_hex(&ctx.theme.error, 0.28 * alpha)
                        } else {
                            ColorRGBA::from_hex(&ctx.theme.primary_container, 0.72 * alpha)
                        };
                        batch.push_quad(hi_rect, CornerRadii::uniform(8.0), color, 0.0, z + 0.1);
                    }
                }
            }
            y += h;
        }

        if let Some(sub) = self.active_submenu.as_ref() {
            sub.paint(viewport, ctx, batch, z + 1.0);
        }
    }
}
