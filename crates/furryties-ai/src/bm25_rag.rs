//! Okapi BM25 (`k1 = 1.5, b = 0.75`) local workspace Retrieval-Augmented Generation
//! (RAG) engine for `furryties-ai`.
//!
//! Features:
//! - Code-aware identifier tokenizer splitting `snake_case`, `camelCase`, `PascalCase`,
//!   and path segments while filtering common stopwords
//! - `walkdir`-based workspace scanner skipping build/VCS directories (`target`,
//!   `node_modules`, `.git`, `dist`) and binary artifacts
//! - Overlapping line-numbered source chunks with path/symbol score boosts
//! - Token-budgeted Markdown context formatter with clickable `path:start-end` citations

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const BM25_K1: f64 = 1.5;
const BM25_B: f64 = 0.75;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".next",
    ".cache",
    "__pycache__",
];

const ALLOWED_EXTENSIONS: &[&str] = &[
    "rs", "toml", "md", "ts", "tsx", "js", "jsx", "py", "c", "h", "cpp", "hpp", "glsl", "wgsl",
    "sh", "yml", "yaml", "json", "css", "html", "conf", "ini", "sql",
];

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "are", "was", "were", "have", "has",
    "had", "not", "but", "into", "onto", "over", "under", "what", "when", "where", "how", "why",
];

/// Indexed overlapping chunk of a workspace file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedChunk {
    pub doc_id: usize,
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
    pub token_count: usize,
}

/// Ranked BM25 retrieval hit with citation metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RagHit {
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub score: f64,
    pub matched_terms: Vec<String>,
    pub content: String,
}

impl RagHit {
    pub fn citation_label(&self) -> String {
        format!("{}:{}-{}", self.path.display(), self.start_line, self.end_line)
    }
}

/// Code-aware tokenizer splitting punctuation, `snake_case`, and `camelCase`/`PascalCase`.
pub fn tokenize_code(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut raw_word = String::new();

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            raw_word.push(ch);
        } else if !raw_word.is_empty() {
            push_split_identifier(&raw_word, &mut tokens);
            raw_word.clear();
        }
    }
    if !raw_word.is_empty() {
        push_split_identifier(&raw_word, &mut tokens);
    }

    tokens
}

fn push_split_identifier(word: &str, out: &mut Vec<String>) {
    let lower_full = word.to_ascii_lowercase();
    if lower_full.len() >= 2 && !STOPWORDS.contains(&lower_full.as_str()) {
        out.push(lower_full.clone());
    }

    // Split camelCase / PascalCase boundaries (e.g. LiquidGlassUniforms -> liquid, glass, uniforms).
    let chars: Vec<char> = word.chars().collect();
    let mut part = String::new();
    let mut subparts = Vec::new();
    for i in 0..chars.len() {
        let c = chars[i];
        let boundary = i > 0
            && c.is_ascii_uppercase()
            && (chars[i - 1].is_ascii_lowercase()
                || (i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase()));
        if boundary && !part.is_empty() {
            subparts.push(part.to_ascii_lowercase());
            part.clear();
        }
        part.push(c);
    }
    if !part.is_empty() {
        subparts.push(part.to_ascii_lowercase());
    }

    if subparts.len() > 1 {
        for sub in subparts {
            if sub.len() >= 2 && sub != lower_full && !STOPWORDS.contains(&sub.as_str()) {
                out.push(sub);
            }
        }
    }
}

/// Okapi BM25 inverted-index search engine over local workspace source files.
#[derive(Debug, Clone, Default)]
pub struct Bm25WorkspaceIndex {
    chunks: Vec<IndexedChunk>,
    /// Inverted index: term -> Vec<(doc_id, term_frequency)>
    postings: HashMap<String, Vec<(usize, u32)>>,
    total_tokens: usize,
    indexed_files: usize,
}

impl Bm25WorkspaceIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn file_count(&self) -> usize {
        self.indexed_files
    }

    pub fn vocab_size(&self) -> usize {
        self.postings.len()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.postings.clear();
        self.total_tokens = 0;
        self.indexed_files = 0;
    }

    /// Indexes a single document by splitting into overlapping line windows.
    pub fn add_document(
        &mut self,
        path: impl Into<PathBuf>,
        content: &str,
        chunk_lines: usize,
        overlap_lines: usize,
    ) -> usize {
        let path = path.into();
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() {
            return 0;
        }
        let step = chunk_lines.max(4).saturating_sub(overlap_lines.min(chunk_lines / 2)).max(1);
        let path_tokens = tokenize_code(&path.to_string_lossy());
        let mut added = 0usize;
        let mut start = 0usize;

        while start < lines.len() {
            let end = (start + chunk_lines.max(4)).min(lines.len());
            let slice = lines[start..end].join("\n");
            let mut body_tokens = tokenize_code(&slice);
            // Weight filename/path tokens so file-name queries rank accurately.
            body_tokens.extend(path_tokens.iter().cloned());

            if !body_tokens.is_empty() {
                let doc_id = self.chunks.len();
                let mut tf: HashMap<String, u32> = HashMap::new();
                for tok in &body_tokens {
                    *tf.entry(tok.clone()).or_insert(0) += 1;
                }
                for (term, freq) in tf {
                    self.postings.entry(term).or_default().push((doc_id, freq));
                }
                self.total_tokens += body_tokens.len();
                self.chunks.push(IndexedChunk {
                    doc_id,
                    path: path.clone(),
                    start_line: start + 1,
                    end_line: end,
                    content: slice,
                    token_count: body_tokens.len(),
                });
                added += 1;
            }

            if end == lines.len() {
                break;
            }
            start += step;
        }

        if added > 0 {
            self.indexed_files += 1;
        }
        added
    }

    /// Recursively indexes supported text/source files under `root`, respecting `max_files`
    /// and `max_file_bytes` safety ceilings.
    pub fn index_workspace(
        &mut self,
        root: &Path,
        chunk_lines: usize,
        overlap_lines: usize,
        max_files: usize,
        max_file_bytes: u64,
    ) -> usize {
        let mut files_done = 0usize;
        let walker = WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                if entry.file_type().is_dir() {
                    !SKIP_DIRS.contains(&name.as_ref())
                } else {
                    true
                }
            });

        for entry in walker.flatten() {
            if files_done >= max_files {
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            let Some(ext_str) = ext else {
                continue;
            };
            if !ALLOWED_EXTENSIONS.contains(&ext_str.as_str()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() == 0 || meta.len() > max_file_bytes {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let rel = path.strip_prefix(root).unwrap_or(path);
            if self.add_document(rel, &text, chunk_lines, overlap_lines) > 0 {
                files_done += 1;
            }
        }
        files_done
    }

    /// Executes an Okapi BM25 query returning up to `top_k` highest-scoring chunks.
    pub fn search(&self, query: &str, top_k: usize) -> Vec<RagHit> {
        if self.chunks.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let q_tokens = tokenize_code(query);
        if q_tokens.is_empty() {
            return Vec::new();
        }
        let unique_terms: Vec<String> = {
            let mut seen = HashSet::new();
            q_tokens
                .into_iter()
                .filter(|t| seen.insert(t.clone()))
                .collect()
        };

        let n_docs = self.chunks.len() as f64;
        let avg_dl = (self.total_tokens as f64 / n_docs).max(1.0);

        let mut scores: HashMap<usize, (f64, Vec<String>)> = HashMap::new();
        for term in &unique_terms {
            let Some(list) = self.postings.get(term) else {
                continue;
            };
            let df = list.len() as f64;
            let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.0);

            for &(doc_id, tf_u32) in list {
                let tf = f64::from(tf_u32);
                let dl = self.chunks[doc_id].token_count as f64;
                let denom = tf + BM25_K1 * (1.0 - BM25_B + BM25_B * (dl / avg_dl));
                let term_score = idf * ((tf * (BM25_K1 + 1.0)) / denom.max(1e-9));
                let entry = scores.entry(doc_id).or_insert_with(|| (0.0, Vec::new()));
                entry.0 += term_score;
                entry.1.push(term.clone());
            }
        }

        // Exact phrase boost when full lowercased query appears verbatim inside a chunk.
        let lower_query = query.trim().to_ascii_lowercase();
        let mut ranked: Vec<RagHit> = scores
            .into_iter()
            .map(|(doc_id, (mut score, matched_terms))| {
                let chunk = &self.chunks[doc_id];
                if lower_query.len() >= 4
                    && chunk.content.to_ascii_lowercase().contains(&lower_query)
                {
                    score *= 1.35;
                }
                RagHit {
                    path: chunk.path.clone(),
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    score,
                    matched_terms,
                    content: chunk.content.clone(),
                }
            })
            .collect();

        ranked.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.start_line.cmp(&b.start_line))
        });
        ranked.truncate(top_k);
        ranked
    }

    /// Formats retrieved hits into a token-budgeted Markdown context block suitable for
    /// Ollama system prompt injection (approximating 1 token ≈ 4 UTF-8 bytes).
    pub fn format_prompt_context(hits: &[RagHit], max_tokens: usize) -> String {
        if hits.is_empty() || max_tokens == 0 {
            return String::new();
        }
        let max_chars = max_tokens.saturating_mul(4);
        let mut out = String::from("### Retrieved Workspace Context\n");
        for hit in hits {
            let block = format!(
                "\n[{} | score {:.2}]\n```\n{}\n```\n",
                hit.citation_label(),
                hit.score,
                hit.content
            );
            if out.len() + block.len() > max_chars {
                break;
            }
            out.push_str(&block);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_tokenizer_splits_camel_and_snake_case() {
        let toks = tokenize_code("LiquidGlassUniforms drm_blitter_flush");
        assert!(toks.contains(&"liquid".to_string()));
        assert!(toks.contains(&"glass".to_string()));
        assert!(toks.contains(&"uniforms".to_string()));
        assert!(toks.contains(&"drm".to_string()));
        assert!(toks.contains(&"blitter".to_string()));
    }

    #[test]
    fn bm25_ranks_most_relevant_chunk_and_respects_token_budget() {
        let mut idx = Bm25WorkspaceIndex::new();
        idx.add_document(
            "crates/furryties-compositor/src/drm_blitter.rs",
            "pub struct Xrgb8888Canvas {\n    pub pitch: usize,\n}\npub fn rounded_box_sdf() {}\n",
            20,
            4,
        );
        idx.add_document(
            "crates/furryties-shell/src/topbar.rs",
            "pub struct TopBar {\n    pub clock_text: String,\n}\n",
            20,
            4,
        );

        let hits = idx.search("Xrgb8888Canvas rounded_box_sdf", 3);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].path,
            PathBuf::from("crates/furryties-compositor/src/drm_blitter.rs")
        );
        assert!(hits[0].score > 0.0);

        let ctx = Bm25WorkspaceIndex::format_prompt_context(&hits, 128);
        assert!(ctx.contains("drm_blitter.rs:1-4"));
        assert!(ctx.len() <= 512);
    }
}
