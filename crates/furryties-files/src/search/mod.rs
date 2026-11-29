//! Search subsystem for `furryties-files`: fuzzy filename ranking and regex content grep.

pub mod fuzzy;
pub mod indexer;

use crate::search::fuzzy::SearchFilter;
use crate::search::indexer::ranked_fuzzy_find;
use std::path::{Path, PathBuf};

/// Searches up to `max_results` files under `root` whose filename matches `query`.
pub fn fuzzy_find(root: &Path, query: &str, max_results: usize) -> Vec<PathBuf> {
    ranked_fuzzy_find(root, query, &SearchFilter::default(), 4, max_results)
        .into_iter()
        .map(|h| h.path)
        .collect()
}
