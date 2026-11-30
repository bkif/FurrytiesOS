//! `furryties-pkg` — Native Arch Linux ALPM + AUR package manager with PKGBUILD security auditing,
//! dependency & conflict solver, mirrorlist ranking, package cache planner, Btrfs pre-upgrade
//! snapshots/rollback, and Liquid Glass `furryties-ui` dashboard.

pub mod alpm;
pub mod aur;
pub mod cache;
pub mod dag_planner;
pub mod mirrorlist;
pub mod orphans;
pub mod resolver;
pub mod snapshots;
pub mod transaction;
pub mod ui;

use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::compute_layout;
use furryties_ui::math::{Rect, Vec2};
use furryties_ui::renderer::pipeline::RenderBatch;

/// High-level `furryties-pkg` application container managing engine state, UI tabs, and frame rendering.
pub struct PkgApp {
    pub manager: transaction::PackageManager,
    pub ui_state: ui::PkgUiState,
    pub theme: ThemeTokens,
}

impl PkgApp {
    pub fn new(manager: transaction::PackageManager) -> Self {
        Self {
            manager,
            ui_state: ui::PkgUiState {
                active_tab: ui::PkgTab::Installed,
                search_query: String::new(),
                auto_snapshot: true,
            },
            theme: ThemeTokens::default(),
        }
    }

    pub fn from_system() -> Self {
        Self::new(transaction::PackageManager::from_system_pacman())
    }

    pub fn switch_tab(&mut self, tab: ui::PkgTab) {
        self.ui_state.active_tab = tab;
    }

    pub fn set_search(&mut self, query: impl Into<String>) {
        self.ui_state.search_query = query.into();
    }

    /// Renders a single Liquid Glass UI frame of `furryties-pkg` into an `furryties-ui` [`RenderBatch`].
    pub fn render_frame(&self, viewport: Vec2) -> RenderBatch {
        let root = ui::build_pkg_ui(&self.manager, &self.ui_state, &self.theme);
        let layout_tree = root.to_layout_node();
        let layouts = compute_layout(
            &layout_tree,
            Rect::new(0.0, 0.0, viewport.x, viewport.y),
        );
        let mut batch = RenderBatch::new();
        batch.emit_tree(&root, &layouts, &self.theme);
        batch
    }
}
