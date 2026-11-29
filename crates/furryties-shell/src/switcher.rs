//! `Alt+Tab` / `Super+Tab` Most-Recently-Used (MRU) Liquid Glass window switcher
//! overlay with workspace filtering, live aspect-ratio preview cards, and keyboard cycling.

use furryties_ipc::types::{ThemeTokens, WindowInfo, WorkspaceSnapshot};
use furryties_ui::layout::{AlignItems, Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Filter scope for the Alt+Tab window switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherScope {
    AllWorkspaces,
    CurrentWorkspaceOnly,
}

/// MRU window switcher state.
#[derive(Debug, Default)]
pub struct WindowSwitcher {
    pub visible: bool,
    pub scope: SwitcherScope,
    pub mru_order: Vec<u64>,
    pub entries: Vec<WindowInfo>,
    pub selected_index: usize,
}

impl Default for SwitcherScope {
    fn default() -> Self {
        Self::AllWorkspaces
    }
}

impl WindowSwitcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a window gaining focus so MRU ordering stays accurate.
    pub fn record_focus(&mut self, window_id: u64) {
        self.mru_order.retain(|&id| id != window_id);
        self.mru_order.insert(0, window_id);
    }

    /// Opens the switcher populated from `workspaces`, pre-selecting the second MRU window.
    pub fn open(&mut self, workspaces: &[WorkspaceSnapshot], scope: SwitcherScope) {
        self.scope = scope;
        let mut all: Vec<WindowInfo> = workspaces
            .iter()
            .filter(|ws| scope == SwitcherScope::AllWorkspaces || ws.active)
            .flat_map(|ws| ws.windows.iter().cloned())
            .collect();

        all.sort_by_key(|w| {
            self.mru_order
                .iter()
                .position(|&id| id == w.id)
                .unwrap_or(usize::MAX)
        });

        self.entries = all;
        self.visible = !self.entries.is_empty();
        self.selected_index = if self.entries.len() > 1 { 1 } else { 0 };
    }

    pub fn step_next(&mut self) {
        if !self.entries.is_empty() {
            self.selected_index = (self.selected_index + 1) % self.entries.len();
        }
    }

    pub fn step_prev(&mut self) {
        if !self.entries.is_empty() {
            self.selected_index = if self.selected_index == 0 {
                self.entries.len() - 1
            } else {
                self.selected_index - 1
            };
        }
    }

    /// Commits the currently highlighted window, closes the overlay, and returns its `(window_id, workspace_id)`.
    pub fn commit(&mut self) -> Option<(u64, u8)> {
        if !self.visible {
            return None;
        }
        self.visible = false;
        let win = self.entries.get(self.selected_index)?.clone();
        self.record_focus(win.id);
        Some((win.id, win.workspace_id))
    }

    pub fn cancel(&mut self) {
        self.visible = false;
    }

    pub fn selected(&self) -> Option<&WindowInfo> {
        self.entries.get(self.selected_index)
    }

    pub fn build_tree(&self, theme: &ThemeTokens) -> Option<Widget> {
        if !self.visible || self.entries.is_empty() {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let selected_tint = ColorRGBA::from_hex(&theme.primary_container, 0.55);

        let mut cards = Vec::with_capacity(self.entries.len().min(8));
        for (idx, win) in self.entries.iter().take(8).enumerate() {
            let is_sel = idx == self.selected_index;
            let aspect = if win.height > 0 {
                (win.width as f32 / win.height as f32).clamp(0.8, 2.2)
            } else {
                1.6
            };
            let card_w = (96.0 * aspect).clamp(120.0, 200.0);
            cards.push(
                Widget::new(
                    910 + idx as u64,
                    WidgetKind::GlassPanel {
                        radii: CornerRadii::CARD,
                        tint_override: if is_sel { Some(selected_tint) } else { None },
                    },
                )
                .with_style(LayoutStyle {
                    direction: Direction::Column,
                    padding: Edges::all(10.0),
                    gap: 4.0,
                    width: Some(card_w),
                    height: Some(110.0),
                    ..Default::default()
                })
                .with_children(vec![
                    Widget::new(
                        950 + idx as u64,
                        WidgetKind::Label {
                            text: format!("[WS {}] {}", win.workspace_id, win.app_id),
                            font_size: 11.5,
                            color: on_surface.with_alpha(0.75),
                        },
                    ),
                    Widget::new(
                        970 + idx as u64,
                        WidgetKind::Label {
                            text: win.title.clone(),
                            font_size: 13.0,
                            color: on_surface,
                        },
                    ),
                ]),
            );
        }

        Some(
            Widget::new(
                900,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::uniform(22.0),
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Row,
                padding: Edges::all(16.0),
                gap: 12.0,
                align_items: AlignItems::Center,
                ..Default::default()
            })
            .with_children(cards),
        )
    }
}
