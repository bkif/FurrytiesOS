//! Single-buffer and project-wide ripgrep-style literal/regex search and atomic replace.

use crate::buffer::{EditGroup, TextBuffer, TextEdit};
use regex::{Regex, RegexBuilder};
use std::fs;
use std::path::{Path, PathBuf};

/// Search configuration flags.
#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub use_regex: bool,
    pub whole_word: bool,
}

/// Single match located within a buffer or workspace file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub path: Option<PathBuf>,
    pub line: usize,
    pub col: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub line_preview: String,
}

/// Compiles a search pattern respecting literal, whole-word, and case sensitivity flags.
pub fn compile_pattern(query: &str, opts: &SearchOptions) -> anyhow::Result<Regex> {
    let raw = if opts.use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let wrapped = if opts.whole_word {
        format!(r"\b{raw}\b")
    } else {
        raw
    };
    let re = RegexBuilder::new(&wrapped)
        .case_insensitive(!opts.case_sensitive)
        .build()?;
    Ok(re)
}

/// Finds all matches of `query` inside `buf`.
pub fn search_buffer(buf: &TextBuffer, query: &str, opts: &SearchOptions) -> anyhow::Result<Vec<SearchMatch>> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = compile_pattern(query, opts)?;
    let full = buf.to_string_content();
    let mut out = Vec::new();
    for m in re.find_iter(&full) {
        let (line, col) = buf.byte_to_line_col(m.start());
        let line_preview = buf.line(line).unwrap_or_default();
        out.push(SearchMatch {
            path: buf.path.clone(),
            line,
            col,
            start_byte: m.start(),
            end_byte: m.end(),
            line_preview,
        });
    }
    Ok(out)
}

/// Replaces all matches in `buf` atomically and returns an undoable [`EditGroup`].
pub fn replace_all_in_buffer(
    buf: &mut TextBuffer,
    query: &str,
    replacement: &str,
    opts: &SearchOptions,
) -> anyhow::Result<Option<EditGroup>> {
    let matches = search_buffer(buf, query, opts)?;
    if matches.is_empty() {
        return Ok(None);
    }
    let mut edits = Vec::with_capacity(matches.len());
    for m in matches.iter().rev() {
        let old_text = buf.replace(m.start_byte, m.end_byte, replacement);
        edits.push(TextEdit {
            start: m.start_byte,
            old_text,
            new_text: replacement.to_string(),
        });
    }
    edits.reverse();
    Ok(Some(EditGroup {
        label: format!("replace-all '{query}' -> '{replacement}'"),
        edits,
        cursors_before: vec![0],
        cursors_after: vec![0],
    }))
}

/// Searches across a list of workspace file paths, skipping binary/unreadable files.
pub fn search_workspace_files(
    files: &[PathBuf],
    query: &str,
    opts: &SearchOptions,
    max_matches: usize,
) -> anyhow::Result<Vec<SearchMatch>> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = compile_pattern(query, opts)?;
    let mut out = Vec::new();

    for path in files {
        if out.len() >= max_matches {
            break;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        if content.as_bytes().contains(&0) {
            continue;
        }
        let mut line_start_byte = 0usize;
        for (line_idx, line_str) in content.lines().enumerate() {
            for m in re.find_iter(line_str) {
                let col = line_str[..m.start()].chars().count();
                out.push(SearchMatch {
                    path: Some(path.clone()),
                    line: line_idx,
                    col,
                    start_byte: line_start_byte + m.start(),
                    end_byte: line_start_byte + m.end(),
                    line_preview: line_str.trim().to_string(),
                });
                if out.len() >= max_matches {
                    break;
                }
            }
            if out.len() >= max_matches {
                break;
            }
            line_start_byte += line_str.len() + 1;
        }
    }

    Ok(out)
}

/// Formats a compact `file:line:col` reference relative to `workspace_root`.
pub fn format_match_location(m: &SearchMatch, workspace_root: &Path) -> String {
    let display = m
        .path
        .as_deref()
        .map(|p| p.strip_prefix(workspace_root).unwrap_or(p).display().to_string())
        .unwrap_or_else(|| "<buffer>".into());
    format!("{}:{}:{}", display, m.line + 1, m.col + 1)
}
