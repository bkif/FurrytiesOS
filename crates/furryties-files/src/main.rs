//! `furryties-files` — FurrytiesOS native Liquid Glass file manager binary.

use anyhow::Result;
use furryties_files::bookmarks::BookmarkStore;
use furryties_files::preview::load_preview;
use furryties_files::tabs::FileTabManager;
use furryties_files::ui::build_workspace_ui;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::compute_layout;
use furryties_ui::math::Rect;
use furryties_ui::renderer::pipeline::RenderBatch;
use std::path::PathBuf;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furryties_files=info".into()),
        )
        .init();

    let start_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"));

    let mut tabs = FileTabManager::new(start_dir.clone());
    tabs.active_mut().refresh().await;
    let bookmarks = BookmarkStore::discover();

    let preview = if let Some(first) = tabs.active().focused_entry() {
        Some(load_preview(&first.path, 32 * 1024).await)
    } else {
        None
    };

    info!(
        dir = %start_dir.display(),
        entries = tabs.active().entries.len(),
        mounts = bookmarks.mounts.len(),
        "furryties-files initialized"
    );

    let theme = ThemeTokens::default();
    let tree = build_workspace_ui(&tabs, &bookmarks, preview.as_ref(), &theme);
    let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, 1280.0, 760.0));
    let mut batch = RenderBatch::new();
    batch.emit_tree(&tree, &layout, &theme);
    info!(draw_commands = batch.commands.len(), "rendered initial frame");
    Ok(())
}
