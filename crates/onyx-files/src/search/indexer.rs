//! Directory walker, ranked fuzzy filename indexer, and fast UTF-8 regex content grep.

use crate::search::fuzzy::{score_filename, SearchFilter};
use regex::RegexBuilder;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SKIPPED_DIRS: [&str; 5] = [".git", "target", "node_modules", ".cache", "__pycache__"];

/// Ranked filename search hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSearchHit {
    pub path: PathBuf,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub score: i32,
    pub match_indices: Vec<usize>,
}

/// Content grep hit inside a UTF-8 file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentGrepHit {
    pub path: PathBuf,
    pub line_number: usize,
    pub column: usize,
    pub snippet: String,
}

/// Searches `root` up to `max_depth` for files matching `query` and `filter`, sorted by relevance.
pub fn ranked_fuzzy_find(
    root: &Path,
    query: &str,
    filter: &SearchFilter,
    max_depth: usize,
    max_results: usize,
) -> Vec<FileSearchHit> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }

    let mut hits = Vec::new();
    let walker = WalkDir::new(root)
        .max_depth(max_depth.max(1))
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if e.file_type().is_dir() && SKIPPED_DIRS.iter().any(|s| *s == name) {
                return false;
            }
            filter.include_hidden || !name.starts_with('.')
        });

    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        let is_dir = entry.file_type().is_dir();
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if !filter.accepts(path, is_dir, size_bytes) {
            continue;
        }

        let name = entry.file_name().to_string_lossy();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();

        let matched = score_filename(q, &name)
            .map(|(s, idx)| (s + 40, idx))
            .or_else(|| score_filename(q, &rel));

        if let Some((score, match_indices)) = matched {
            hits.push(FileSearchHit {
                path: path.to_path_buf(),
                rel_path: rel,
                is_dir,
                size_bytes,
                score,
                match_indices,
            });
        }
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.rel_path.cmp(&b.rel_path)));
    hits.truncate(max_results);
    hits
}

/// Searches UTF-8 file contents under `root` for `pattern` (skipping binaries and files > 2 MiB).
pub fn grep_content(
    root: &Path,
    pattern: &str,
    case_sensitive: bool,
    max_results: usize,
) -> Vec<ContentGrepHit> {
    if pattern.is_empty() {
        return Vec::new();
    }
    let Ok(re) = RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let walker = WalkDir::new(root)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && SKIPPED_DIRS.iter().any(|s| *s == name))
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if len == 0 || len > 2 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if bytes.iter().take(512).any(|&b| b == 0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if let Some(m) = re.find(line) {
                out.push(ContentGrepHit {
                    path: entry.path().to_path_buf(),
                    line_number: idx + 1,
                    column: line[..m.start()].chars().count() + 1,
                    snippet: line.trim().chars().take(120).collect(),
                });
                if out.len() >= max_results {
                    return out;
                }
            }
        }
    }
    out
}
