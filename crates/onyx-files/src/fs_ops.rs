//! Async filesystem operations (list, copy, move, delete, rename).

use anyhow::Result;
use std::path::{Path, PathBuf};

/// Metadata for a single directory entry.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
}

/// Lists all entries in `dir`, sorting directories first then alphabetically.
pub async fn list_dir(dir: &Path) -> Result<Vec<FileEntry>> {
    let mut rd = tokio::fs::read_dir(dir).await?;
    let mut entries = Vec::new();
    while let Some(item) = rd.next_entry().await? {
        let meta = item.metadata().await.ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        entries.push(FileEntry {
            name: item.file_name().to_string_lossy().to_string(),
            path: item.path(),
            is_dir,
            size_bytes,
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

pub async fn copy_file(src: &Path, dst: &Path) -> Result<u64> {
    Ok(tokio::fs::copy(src, dst).await?)
}

pub async fn rename_path(src: &Path, dst: &Path) -> Result<()> {
    tokio::fs::rename(src, dst).await?;
    Ok(())
}

pub async fn delete_path(path: &Path) -> Result<()> {
    let meta = tokio::fs::metadata(path).await?;
    if meta.is_dir() {
        tokio::fs::remove_dir_all(path).await?;
    } else {
        tokio::fs::remove_file(path).await?;
    }
    Ok(())
}
