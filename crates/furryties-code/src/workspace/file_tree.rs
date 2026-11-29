//! Workspace file tree explorer and fuzzy Quick-Open (`Ctrl+P`) index.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".venv", "__pycache__", "dist"];

/// Single flattened row in the IDE File Explorer sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeRow {
    pub path: PathBuf,
    pub display_name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

/// Workspace file explorer and Quick-Open file index.
#[derive(Debug, Clone)]
pub struct WorkspaceFileTree {
    pub root: PathBuf,
    pub expanded_dirs: BTreeSet<PathBuf>,
    pub all_files: Vec<PathBuf>,
}

impl WorkspaceFileTree {
    pub fn scan(root: impl AsRef<Path>, max_files: usize) -> Self {
        let root_buf = root.as_ref().to_path_buf();
        let mut expanded_dirs = BTreeSet::new();
        expanded_dirs.insert(root_buf.clone());

        let mut all_files = Vec::new();
        let walker = WalkDir::new(&root_buf)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                if e.file_type().is_dir() && IGNORED_DIRS.contains(&name.as_ref()) {
                    return false;
                }
                true
            });

        for entry in walker.flatten() {
            if entry.file_type().is_file() {
                all_files.push(entry.into_path());
                if all_files.len() >= max_files {
                    break;
                }
            }
        }

        Self {
            root: root_buf,
            expanded_dirs,
            all_files,
        }
    }

    pub fn toggle_dir(&mut self, dir: &Path) {
        if !self.expanded_dirs.remove(dir) {
            self.expanded_dirs.insert(dir.to_path_buf());
        }
    }

    /// Returns visible tree rows respecting `expanded_dirs`.
    pub fn visible_rows(&self, max_rows: usize) -> Vec<FileTreeRow> {
        let mut rows = Vec::new();
        self.collect_dir(&self.root, 0, max_rows, &mut rows);
        rows
    }

    fn collect_dir(&self, dir: &Path, depth: usize, max_rows: usize, out: &mut Vec<FileTreeRow>) {
        if out.len() >= max_rows {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by(|a, b| {
            let a_dir = a.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let b_dir = b.file_type().map(|t| t.is_dir()).unwrap_or(false);
            b_dir
                .cmp(&a_dir)
                .then_with(|| a.file_name().to_string_lossy().cmp(&b.file_name().to_string_lossy()))
        });

        for entry in entries {
            if out.len() >= max_rows {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir && IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            let expanded = is_dir && self.expanded_dirs.contains(&path);
            out.push(FileTreeRow {
                path: path.clone(),
                display_name: name,
                depth,
                is_dir,
                expanded,
            });
            if expanded {
                self.collect_dir(&path, depth + 1, max_rows, out);
            }
        }
    }

    /// Fuzzy subsequence Quick-Open (`Ctrl+P`) search across indexed workspace files.
    pub fn quick_open(&self, query: &str, limit: usize) -> Vec<PathBuf> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.all_files.iter().take(limit).cloned().collect();
        }
        let mut scored: Vec<(i32, &PathBuf)> = self
            .all_files
            .iter()
            .filter_map(|p| {
                let rel = p
                    .strip_prefix(&self.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let mut score = 0i32;
                let mut idx = 0usize;
                let rel_chars: Vec<char> = rel.chars().collect();
                for qc in q.chars() {
                    let mut found = None;
                    while idx < rel_chars.len() {
                        if rel_chars[idx] == qc {
                            found = Some(idx);
                            idx += 1;
                            break;
                        }
                        idx += 1;
                    }
                    let pos = found?;
                    score += 10;
                    if pos == 0 || matches!(rel_chars.get(pos.saturating_sub(1)), Some('/' | '_' | '-')) {
                        score += 12;
                    }
                }
                if p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_ascii_lowercase().contains(&q))
                    .unwrap_or(false)
                {
                    score += 30;
                }
                Some((score, p))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        scored.into_iter().take(limit).map(|(_, p)| p.clone()).collect()
    }
}
