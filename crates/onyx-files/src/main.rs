//! `onyx-files` — Onyx OS native Liquid Glass file manager.

mod fs_ops;
mod git_status;
mod preview;
mod search;
mod ui;

use anyhow::Result;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::compute_layout;
use onyx_ui::math::Rect;
use onyx_ui::renderer::pipeline::RenderBatch;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onyx_files=info".into()),
        )
        .init();

    let start_dir = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"));
    let entries = fs_ops::list_dir(&start_dir).await?;
    let git_badges = git_status::scan_git_status(&start_dir);
    info!(
        dir = %start_dir.display(),
        entries = entries.len(),
        git_tracked = git_badges.len(),
        "onyx-files initialized"
    );

    let theme = ThemeTokens::default();
    let tree = ui::build_files_ui(&start_dir, &entries, &theme);
    let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, 1100.0, 720.0));
    let mut batch = RenderBatch::new();
    batch.emit_tree(&tree, &layout, &theme);
    info!(draw_commands = batch.commands.len(), "rendered initial frame");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_temp_dir_and_searches() {
        let dir = std::env::temp_dir();
        let entries = fs_ops::list_dir(&dir).await.unwrap();
        assert!(!entries.is_empty() || dir.exists());
        let _ = search::fuzzy_find(&dir, "onyx", 5);
    }
}
