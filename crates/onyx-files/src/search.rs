//! Incremental fuzzy filename search powered by `walkdir`.

use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Searches up to `max_results` files under `root` whose filename matches `query`.
pub fn fuzzy_find(root: &Path, query: &str, max_results: usize) -> Vec<PathBuf> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root).max_depth(4).into_iter().flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.contains(&q) {
            out.push(entry.into_path());
            if out.len() >= max_results {
                break;
            }
        }
    }
    out
}
