//! `Super+Space` unified Liquid Glass launcher orchestrating XDG desktop app search,
//! scientific calculator/unit converter, searchable clipboard history, and prefix plugins.

pub mod calc;
pub mod clipboard;
pub mod desktop_index;
pub mod fuzzy;
pub mod plugins;

use crate::launcher::calc::{eval_expr as calc_eval_expr, evaluate_query};
use crate::launcher::clipboard::LauncherClipboard;
use crate::launcher::desktop_index::{DesktopEntry, DesktopIndex};
use crate::launcher::plugins::{
    query_open_windows, query_path_jump, query_symbols, query_system_commands, PluginAction,
};
use furryties_ipc::types::{ThemeTokens, WorkspaceSnapshot};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use std::path::Path;

pub use crate::launcher::calc::eval_expr;
pub use crate::launcher::desktop_index::parse_desktop_file;

/// Unified launcher result row displayed inside the command palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherResult {
    pub title: String,
    pub subtitle: String,
    pub badge: &'static str,
    pub score: i32,
    pub action: PluginAction,
}

/// Complete `Super+Space` launcher state.
#[derive(Debug)]
pub struct Launcher {
    pub visible: bool,
    pub query: String,
    pub selected_index: usize,
    pub index: DesktopIndex,
    pub clipboard: LauncherClipboard,
}

impl Launcher {
    pub fn new() -> Self {
        let mut index = DesktopIndex::new();
        index.scan_standard_dirs();
        index.ensure_furryties_defaults();
        Self {
            visible: false,
            query: String::new(),
            selected_index: 0,
            index,
            clipboard: LauncherClipboard::default(),
        }
    }

    pub fn index_applications(&mut self, dir: &Path) {
        self.index.scan_dirs(&[dir.to_path_buf()]);
    }

    pub fn open(&mut self) {
        self.visible = true;
        self.query.clear();
        self.selected_index = 0;
    }

    pub fn close(&mut self) {
        self.visible = false;
        self.query.clear();
        self.selected_index = 0;
    }

    pub fn set_query(&mut self, q: impl Into<String>) {
        self.query = q.into();
        self.selected_index = 0;
    }

    pub fn eval_math(&self) -> Option<f64> {
        calc_eval_expr(self.query.trim())
    }

    /// Searches desktop applications directly.
    pub fn search_apps(&self) -> Vec<&DesktopEntry> {
        self.index
            .search(&self.query, 12)
            .into_iter()
            .map(|h| h.entry)
            .collect()
    }

    /// Evaluates the current query across plugins, calculator, clipboard, and desktop apps.
    pub fn unified_results(&self, workspaces: &[WorkspaceSnapshot], limit: usize) -> Vec<LauncherResult> {
        let q = self.query.trim();

        // Prefix-routed modes
        if let Some(rest) = q.strip_prefix('>') {
            return query_system_commands(rest)
                .into_iter()
                .take(limit)
                .map(|h| LauncherResult {
                    title: h.title,
                    subtitle: h.subtitle,
                    badge: h.badge,
                    score: h.score,
                    action: h.action,
                })
                .collect();
        }
        if let Some(rest) = q.strip_prefix('@') {
            return query_open_windows(rest, workspaces)
                .into_iter()
                .take(limit)
                .map(|h| LauncherResult {
                    title: h.title,
                    subtitle: h.subtitle,
                    badge: h.badge,
                    score: h.score,
                    action: h.action,
                })
                .collect();
        }
        if let Some(rest) = q.strip_prefix(':') {
            return query_symbols(rest)
                .into_iter()
                .take(limit)
                .map(|h| LauncherResult {
                    title: h.title,
                    subtitle: h.subtitle,
                    badge: h.badge,
                    score: h.score,
                    action: h.action,
                })
                .collect();
        }
        if let Some(rest) = q.strip_prefix("cb ") {
            return self
                .clipboard
                .search(rest, limit)
                .into_iter()
                .map(|item| LauncherResult {
                    title: item.preview(64),
                    subtitle: format!("Clipboard · {}", item.source_app),
                    badge: "CLIP",
                    score: 120,
                    action: PluginAction::CopyText(item.text.clone()),
                })
                .collect();
        }
        if q.starts_with('/') || q.starts_with("~/") {
            return query_path_jump(q)
                .into_iter()
                .take(limit)
                .map(|h| LauncherResult {
                    title: h.title,
                    subtitle: h.subtitle,
                    badge: h.badge,
                    score: h.score,
                    action: h.action,
                })
                .collect();
        }

        let mut results = Vec::new();
        if let Some(calc_res) = evaluate_query(q) {
            results.push(LauncherResult {
                title: format!("= {}", calc_res.display),
                subtitle: "Press Enter to copy result".into(),
                badge: "CALC",
                score: 1000,
                action: PluginAction::CopyText(calc_res.display),
            });
        }

        for hit in self.index.search(q, limit) {
            results.push(LauncherResult {
                title: hit.entry.name.clone(),
                subtitle: if hit.entry.comment.is_empty() {
                    hit.entry.exec.clone()
                } else {
                    hit.entry.comment.clone()
                },
                badge: "APP",
                score: hit.score,
                action: PluginAction::SpawnApp(hit.entry.exec.clone()),
            });
        }

        results.sort_by(|a, b| b.score.cmp(&a.score));
        results.truncate(limit);
        results
    }

    pub fn select_next(&mut self, result_count: usize) {
        if result_count > 0 {
            self.selected_index = (self.selected_index + 1) % result_count;
        }
    }

    pub fn select_prev(&mut self, result_count: usize) {
        if result_count > 0 {
            self.selected_index = if self.selected_index == 0 {
                result_count - 1
            } else {
                self.selected_index - 1
            };
        }
    }

    pub fn activate_selected(&mut self, workspaces: &[WorkspaceSnapshot]) -> Option<PluginAction> {
        let results = self.unified_results(workspaces, 10);
        let chosen = results.get(self.selected_index)?.clone();
        if let PluginAction::SpawnApp(ref exec) = chosen.action {
            if let Some(entry) = self.index.entries.iter().find(|e| e.exec == *exec) {
                let id = entry.id.clone();
                self.index.record_launch(&id);
            }
        }
        self.close();
        Some(chosen.action)
    }

    pub fn build_tree(&self, workspaces: &[WorkspaceSnapshot], theme: &ThemeTokens) -> Option<Widget> {
        if !self.visible {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let results = self.unified_results(workspaces, 8);
        let mut children = vec![Widget::new(
            701,
            WidgetKind::TextInput {
                value: self.query.clone(),
                placeholder: "Search apps, >commands, @windows, =math, :symbols…".into(),
                cursor: self.query.len(),
                password: false,
            },
        )];

        if results.is_empty() {
            children.push(Widget::new(
                702,
                WidgetKind::Label {
                    text: "No matching apps or commands".into(),
                    font_size: 13.0,
                    color: on_surface.with_alpha(0.65),
                },
            ));
        } else {
            for (idx, row) in results.iter().enumerate() {
                let marker = if idx == self.selected_index { "▸ " } else { "  " };
                children.push(Widget::new(
                    710 + idx as u64,
                    WidgetKind::Button {
                        label: format!("{marker}[{}] {} — {}", row.badge, row.title, row.subtitle),
                        action_id: format!("launcher:row:{idx}"),
                        radii: CornerRadii::uniform(10.0),
                    },
                ));
            }
        }

        Some(
            Widget::new(
                700,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::uniform(20.0),
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(16.0),
                gap: 8.0,
                width: Some(620.0),
                ..Default::default()
            })
            .with_children(children),
        )
    }
}

impl Default for Launcher {
    fn default() -> Self {
        Self::new()
    }
}
