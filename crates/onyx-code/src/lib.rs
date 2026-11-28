//! `onyx-code` library — Onyx OS native GPU-accelerated code editor & IDE.

pub mod buffer;
pub mod lsp;
pub mod search;
pub mod syntax;
pub mod ui;
pub mod workspace;

use crate::ui::build_ide_ui;
use crate::workspace::EditorWorkspace;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::compute_layout;
use onyx_ui::math::Rect;
use onyx_ui::renderer::pipeline::RenderBatch;
use std::path::Path;

/// Top-level `onyx-code` application wrapper managing workspace, theme, and rendering.
pub struct CodeApp {
    pub workspace: EditorWorkspace,
    pub theme: ThemeTokens,
}

impl CodeApp {
    pub fn open(root: impl AsRef<Path>) -> Self {
        Self {
            workspace: EditorWorkspace::open(root),
            theme: ThemeTokens::default(),
        }
    }

    pub fn render_frame(&self, width: f32, height: f32, visible_lines: usize) -> RenderBatch {
        let tree = build_ide_ui(&self.workspace, &self.theme, visible_lines);
        let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, width, height));
        let mut batch = RenderBatch::new();
        batch.emit_tree(&tree, &layout, &self.theme);
        batch
    }
}
