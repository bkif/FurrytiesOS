//! Fuzzy filename & relative-path matcher with extension, size, and kind filters.

use std::path::Path;

/// Optional search constraints applied before scoring candidates.
#[derive(Debug, Clone, Default)]
pub struct SearchFilter {
    pub extensions: Vec<String>,
    pub min_size_bytes: Option<u64>,
    pub max_size_bytes: Option<u64>,
    pub include_hidden: bool,
    pub dirs_only: bool,
    pub files_only: bool,
}

impl SearchFilter {
    pub fn accepts(&self, path: &Path, is_dir: bool, size_bytes: u64) -> bool {
        if self.dirs_only && !is_dir {
            return false;
        }
        if self.files_only && is_dir {
            return false;
        }
        if !self.include_hidden {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.') {
                    return false;
                }
            }
        }
        if !self.extensions.is_empty() && !is_dir {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !self
                .extensions
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
            {
                return false;
            }
        }
        if let Some(min) = self.min_size_bytes {
            if !is_dir && size_bytes < min {
                return false;
            }
        }
        if let Some(max) = self.max_size_bytes {
            if !is_dir && size_bytes > max {
                return false;
            }
        }
        true
    }
}

/// Scores a fuzzy subsequence match of `query` inside `candidate`, returning
/// `(score, matched_char_indices)` or `None` if not a subsequence.
pub fn score_filename(query: &str, candidate: &str) -> Option<(i32, Vec<usize>)> {
    let q: Vec<char> = query
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let c_orig: Vec<char> = candidate.chars().collect();
    let c_low: Vec<char> = c_orig.iter().map(|c| c.to_ascii_lowercase()).collect();

    let mut indices = Vec::with_capacity(q.len());
    let mut score = 0i32;
    let mut scan = 0usize;
    let mut prev: Option<usize> = None;

    for (qi, &qc) in q.iter().enumerate() {
        let mut best: Option<(usize, i32)> = None;
        for ci in scan..c_low.len() {
            if c_low[ci] != qc {
                continue;
            }
            if c_low.len() - ci < q.len() - qi {
                break;
            }
            let mut s = 14i32;
            if ci == 0 || matches!(c_orig[ci - 1], '/' | '_' | '-' | '.' | ' ') {
                s += 20;
            }
            if let Some(p) = prev {
                if ci == p + 1 {
                    s += 18;
                } else {
                    s -= ((ci - p - 1) as i32).min(12);
                }
            }
            if best.map_or(true, |(_, bs)| s > bs) {
                best = Some((ci, s));
            }
        }
        let (pos, bonus) = best?;
        indices.push(pos);
        score += bonus;
        prev = Some(pos);
        scan = pos + 1;
    }

    let q_str: String = q.iter().collect();
    let c_str: String = c_low.iter().collect();
    if c_str == q_str {
        score += 250;
    } else if c_str.starts_with(&q_str) {
        score += 100;
    } else if c_str.contains(&q_str) {
        score += 40;
    }

    score -= (c_low.len().saturating_sub(q.len()) as i32).min(36);
    Some((score, indices))
}
