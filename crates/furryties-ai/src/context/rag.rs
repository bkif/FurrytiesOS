//! Local workspace BM25 / TF-IDF Retrieval-Augmented Generation (RAG) indexer
//! chunking source code, configs, and Markdown documentation with exact line citations.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Single indexed chunk of a workspace file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RagChunk {
    pub id: usize,
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
    pub term_freq: BTreeMap<String, usize>,
    pub length: usize,
}

/// Ranked RAG retrieval result with BM25 relevance score and line citation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RagSnippet {
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub score: f64,
    pub text: String,
}

/// Local in-memory BM25 search index over workspace text/source files.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceRagIndex {
    pub root: Option<PathBuf>,
    pub chunks: Vec<RagChunk>,
    pub doc_freq: BTreeMap<String, usize>,
    pub avg_chunk_len: f64,
}

const INDEXABLE_EXTENSIONS: &[&str] = &[
    "rs", "toml", "md", "txt", "sh", "json", "yaml", "yml", "wgsl", "glsl", "conf", "ini", "py",
    "ts", "tsx", "js", "c", "h", "cpp", "hpp",
];

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".cache",
    "__pycache__",
];

impl WorkspaceRagIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Recursively indexes source and documentation files under `root` using overlapping line windows.
    pub fn index_directory(
        &mut self,
        root: &Path,
        chunk_lines: usize,
        overlap_lines: usize,
        max_files: usize,
    ) -> usize {
        self.root = Some(root.to_path_buf());
        self.chunks.clear();
        self.doc_freq.clear();

        let stride = chunk_lines.saturating_sub(overlap_lines).max(1);
        let mut files_indexed = 0usize;

        let walker = WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.file_type().is_dir() {
                    if let Some(name) = e.file_name().to_str() {
                        return !IGNORED_DIRS.contains(&name);
                    }
                }
                true
            });

        for entry in walker.flatten() {
            if files_indexed >= max_files {
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !is_indexable_file(path) {
                continue;
            }
            // Skip very large files (> 512 KiB)
            if entry.metadata().map(|m| m.len()).unwrap_or(0) > 512 * 1024 {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(path) else {
                continue;
            };
            let rel_path = path.strip_prefix(root).unwrap_or(path).to_path_buf();
            self.index_text(rel_path, &content, chunk_lines.max(4), stride);
            files_indexed += 1;
        }

        self.recompute_stats();
        files_indexed
    }

    /// Directly indexes an in-memory document (useful for open editor buffers & tests).
    pub fn index_document(&mut self, path: impl Into<PathBuf>, content: &str, chunk_lines: usize) {
        let p = path.into();
        let stride = (chunk_lines / 2).max(1);
        self.index_text(p, content, chunk_lines.max(4), stride);
        self.recompute_stats();
    }

    fn index_text(&mut self, path: PathBuf, content: &str, chunk_lines: usize, stride: usize) {
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() {
            return;
        }
        let mut start = 0usize;
        while start < lines.len() {
            let end = (start + chunk_lines).min(lines.len());
            let slice_text = lines[start..end].join("\n");
            let tokens = tokenize(&slice_text);
            if !tokens.is_empty() {
                let mut tf = BTreeMap::new();
                for tok in &tokens {
                    *tf.entry(tok.clone()).or_insert(0usize) += 1;
                }
                let unique: BTreeSet<&String> = tf.keys().collect();
                for term in unique {
                    *self.doc_freq.entry(term.clone()).or_insert(0usize) += 1;
                }
                let id = self.chunks.len();
                self.chunks.push(RagChunk {
                    id,
                    path: path.clone(),
                    start_line: start + 1,
                    end_line: end,
                    text: slice_text,
                    term_freq: tf,
                    length: tokens.len(),
                });
            }
            if end == lines.len() {
                break;
            }
            start += stride;
        }
    }

    fn recompute_stats(&mut self) {
        if self.chunks.is_empty() {
            self.avg_chunk_len = 0.0;
        } else {
            let total_len: usize = self.chunks.iter().map(|c| c.length).sum();
            self.avg_chunk_len = total_len as f64 / self.chunks.len() as f64;
        }
    }

    /// Retrieves top-`k` relevant snippets using Okapi BM25 (`k1 = 1.5`, `b = 0.75`).
    pub fn query(&self, query_text: &str, top_k: usize) -> Vec<RagSnippet> {
        if self.chunks.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let q_terms: Vec<String> = tokenize(query_text);
        if q_terms.is_empty() {
            return Vec::new();
        }

        let n_docs = self.chunks.len() as f64;
        let avgdl = self.avg_chunk_len.max(1.0);
        let k1 = 1.5_f64;
        let b = 0.75_f64;

        let mut scored: Vec<RagSnippet> = Vec::new();

        for chunk in &self.chunks {
            let dl = chunk.length as f64;
            let mut score = 0.0_f64;
            for term in &q_terms {
                let Some(&tf_raw) = chunk.term_freq.get(term) else {
                    continue;
                };
                let tf = tf_raw as f64;
                let df = *self.doc_freq.get(term).unwrap_or(&0) as f64;
                let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln();
                let numer = tf * (k1 + 1.0);
                let denom = tf + k1 * (1.0 - b + b * (dl / avgdl));
                score += idf * (numer / denom);
            }
            // Small filename bonus when query terms appear directly in file path
            let path_lower = chunk.path.to_string_lossy().to_ascii_lowercase();
            for term in &q_terms {
                if term.len() >= 3 && path_lower.contains(term) {
                    score += 0.6;
                }
            }
            if score > 0.0 {
                scored.push(RagSnippet {
                    path: chunk.path.clone(),
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    score,
                    text: chunk.text.clone(),
                });
            }
        }

        scored.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.start_line.cmp(&b.start_line))
        });
        scored.truncate(top_k);
        scored
    }
}

fn is_indexable_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| matches!(n, "Makefile" | "PKGBUILD" | "Dockerfile" | "LICENSE"))
            .unwrap_or(false);
    };
    INDEXABLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

/// Identifier-aware tokenizer splitting punctuation & snake_case/camelCase terms.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            current.push(ch.to_ascii_lowercase());
        } else if !current.is_empty() {
            if current.len() >= 2 && !is_stopword(&current) {
                out.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.len() >= 2 && !is_stopword(&current) {
        out.push(current);
    }
    out
}

fn is_stopword(w: &str) -> bool {
    matches!(
        w,
        "the" | "and" | "for" | "with" | "that" | "this" | "from" | "are" | "was" | "have" | "not"
    )
}
