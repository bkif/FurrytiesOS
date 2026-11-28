//! Fuzzy completion ranking, trigger-character detection, and LSP snippet expansion.

use crate::lsp::protocol::LspCompletionItem;

/// Ranked completion candidate.
#[derive(Debug, Clone)]
pub struct RankedCompletion {
    pub item: LspCompletionItem,
    pub score: i32,
}

/// Checks whether `ch` should auto-trigger completion for code editing.
pub fn is_trigger_char(ch: char) -> bool {
    matches!(ch, '.' | ':' | '>' | '/')
}

/// Ranks `items` against typed `prefix` using prefix, camelCase, and fuzzy subsequence scoring.
pub fn rank_completions(items: &[LspCompletionItem], prefix: &str, limit: usize) -> Vec<RankedCompletion> {
    let needle = prefix.trim();
    let mut ranked = Vec::new();
    for item in items {
        if needle.is_empty() {
            ranked.push(RankedCompletion {
                item: item.clone(),
                score: 0,
            });
            continue;
        }
        if let Some(score) = fuzzy_score(&item.label, needle) {
            ranked.push(RankedCompletion {
                item: item.clone(),
                score,
            });
        }
    }
    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.item.label.len().cmp(&b.item.label.len()))
            .then_with(|| a.item.label.cmp(&b.item.label))
    });
    ranked.truncate(limit);
    ranked
}

/// Expands basic LSP snippet placeholders (`$1`, `${1:default}`, `$0`) into
/// `(expanded_text, cursor_byte_offset_within_expanded)`.
pub fn expand_snippet(raw: &str) -> (String, usize) {
    let mut out = String::with_capacity(raw.len());
    let mut first_tabstop: Option<usize> = None;
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                if let Some(close) = raw[i + 2..].find('}') {
                    let inner = &raw[i + 2..i + 2 + close];
                    let default_val = inner.split_once(':').map(|(_, v)| v).unwrap_or("");
                    if first_tabstop.is_none() {
                        first_tabstop = Some(out.len());
                    }
                    out.push_str(default_val);
                    i = i + 2 + close + 1;
                    continue;
                }
            } else if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                if first_tabstop.is_none() {
                    first_tabstop = Some(out.len());
                }
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    let caret = first_tabstop.unwrap_or(out.len());
    (out, caret)
}

fn fuzzy_score(haystack: &str, needle: &str) -> Option<i32> {
    let h_lower: Vec<char> = haystack.to_ascii_lowercase().chars().collect();
    let n_lower: Vec<char> = needle.to_ascii_lowercase().chars().collect();
    if n_lower.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut h_idx = 0usize;
    let mut prev_match: Option<usize> = None;

    for &nc in &n_lower {
        let mut found = None;
        while h_idx < h_lower.len() {
            if h_lower[h_idx] == nc {
                found = Some(h_idx);
                h_idx += 1;
                break;
            }
            h_idx += 1;
        }
        let pos = found?;
        score += 10;
        if pos == 0 {
            score += 25;
        }
        if prev_match == Some(pos.saturating_sub(1)) {
            score += 15;
        }
        if pos > 0 && matches!(h_lower[pos - 1], '_' | '-' | ':') {
            score += 12;
        }
        prev_match = Some(pos);
    }
    if haystack.starts_with(needle) {
        score += 40;
    }
    Some(score)
}
