//! Single-buffer Rope & multi-file literal/regex Find & Replace engine for
//! `furryties-code`.
//!
//! Features:
//! - Literal and full regex search with case-sensitivity & whole-word matching
//! - Preserve-case smart replacement (`foo -> bar`, `Foo -> Bar`, `FOO -> BAR`)
//! - Capture-group expansion (`$0`, `$1`, named captures)
//! - Exact `(line, col)` span indexing against [`TextBuffer`]
//! - Wrap-around next/previous match navigation, single replace, and reverse-order
//!   Replace-All guaranteeing zero offset drift across the Rope buffer

use crate::buffer::rope::TextBuffer;
use anyhow::{Context, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Search & replace options configured in the editor's Find/Replace bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindReplaceOptions {
    pub query: String,
    pub replacement: String,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub preserve_case: bool,
}

impl Default for FindReplaceOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            replacement: String::new(),
            use_regex: false,
            case_sensitive: false,
            whole_word: false,
            preserve_case: false,
        }
    }
}

/// One highlighted search hit inside a [`TextBuffer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindMatch {
    pub byte_start: usize,
    pub byte_end: usize,
    pub line: usize,
    pub column: usize,
    pub matched_text: String,
    pub preview_replacement: String,
}

/// Multi-file preview hit for workspace-wide Find & Replace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceReplaceMatch {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub line_preview: String,
    pub replacement_preview: String,
}

/// Stateful Find & Replace bar controller operating on a [`TextBuffer`].
#[derive(Debug, Clone, Default)]
pub struct FindReplaceState {
    pub visible: bool,
    pub replace_expanded: bool,
    pub options: FindReplaceOptions,
    pub matches: Vec<FindMatch>,
    pub active_index: Option<usize>,
    pub last_error: Option<String>,
}

impl FindReplaceState {
    pub fn open(&mut self, with_replace: bool) {
        self.visible = true;
        self.replace_expanded = with_replace;
    }

    pub fn close(&mut self) {
        self.visible = false;
    }

    /// Recomputes all matches against `buf` and preserves or resets `active_index`.
    pub fn refresh_matches(&mut self, buf: &TextBuffer) -> usize {
        self.matches.clear();
        self.last_error = None;
        if self.options.query.is_empty() {
            self.active_index = None;
            return 0;
        }

        let compiled = match compile_search_regex(&self.options) {
            Ok(re) => re,
            Err(err) => {
                self.last_error = Some(err.to_string());
                self.active_index = None;
                return 0;
            }
        };

        let full = buf.to_string_content();
        for caps in compiled.captures_iter(&full) {
            let Some(m) = caps.get(0) else { continue };
            let (line, column) = buf.byte_to_line_col(m.start());
            let matched_text = m.as_str().to_string();
            let raw_repl = if self.options.use_regex {
                let mut dst = String::new();
                caps.expand(&self.options.replacement, &mut dst);
                dst
            } else {
                self.options.replacement.clone()
            };
            let preview_replacement = if self.options.preserve_case {
                apply_preserved_case(&matched_text, &raw_repl)
            } else {
                raw_repl
            };

            self.matches.push(FindMatch {
                byte_start: m.start(),
                byte_end: m.end(),
                line,
                column,
                matched_text,
                preview_replacement,
            });
        }

        self.active_index = if self.matches.is_empty() {
            None
        } else {
            Some(self.active_index.unwrap_or(0).min(self.matches.len() - 1))
        };
        self.matches.len()
    }

    pub fn next_match(&mut self) -> Option<&FindMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let next = match self.active_index {
            Some(i) => (i + 1) % self.matches.len(),
            None => 0,
        };
        self.active_index = Some(next);
        self.matches.get(next)
    }

    pub fn prev_match(&mut self) -> Option<&FindMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let prev = match self.active_index {
            Some(0) | None => self.matches.len() - 1,
            Some(i) => i - 1,
        };
        self.active_index = Some(prev);
        self.matches.get(prev)
    }

    /// Replaces the currently active match inside `buf` and immediately refreshes matches.
    pub fn replace_current(&mut self, buf: &mut TextBuffer) -> bool {
        let Some(idx) = self.active_index else {
            return false;
        };
        let Some(hit) = self.matches.get(idx).cloned() else {
            return false;
        };
        buf.replace(hit.byte_start, hit.byte_end, &hit.preview_replacement);
        self.refresh_matches(buf);
        true
    }

    /// Replaces every match in `buf` in reverse byte order so earlier offsets stay exact.
    pub fn replace_all(&mut self, buf: &mut TextBuffer) -> usize {
        if self.matches.is_empty() {
            self.refresh_matches(buf);
        }
        let hits = std::mem::take(&mut self.matches);
        let count = hits.len();
        for hit in hits.into_iter().rev() {
            buf.replace(hit.byte_start, hit.byte_end, &hit.preview_replacement);
        }
        self.refresh_matches(buf);
        count
    }
}

/// Scans a list of `(path, content)` files for workspace-wide Find & Replace preview hits.
pub fn scan_workspace_replace(
    files: &[(PathBuf, String)],
    options: &FindReplaceOptions,
) -> Result<Vec<WorkspaceReplaceMatch>> {
    if options.query.is_empty() {
        return Ok(Vec::new());
    }
    let re = compile_search_regex(options)?;
    let mut results = Vec::new();

    for (path, content) in files {
        for (line_idx, line_str) in content.lines().enumerate() {
            for caps in re.captures_iter(line_str) {
                let Some(m) = caps.get(0) else { continue };
                let col = line_str[..m.start()].chars().count();
                let raw_repl = if options.use_regex {
                    let mut dst = String::new();
                    caps.expand(&options.replacement, &mut dst);
                    dst
                } else {
                    options.replacement.clone()
                };
                let replacement_preview = if options.preserve_case {
                    apply_preserved_case(m.as_str(), &raw_repl)
                } else {
                    raw_repl
                };
                results.push(WorkspaceReplaceMatch {
                    path: path.clone(),
                    line: line_idx,
                    column: col,
                    line_preview: line_str.to_string(),
                    replacement_preview,
                });
            }
        }
    }
    Ok(results)
}

fn compile_search_regex(opts: &FindReplaceOptions) -> Result<Regex> {
    let base = if opts.use_regex {
        opts.query.clone()
    } else {
        regex::escape(&opts.query)
    };
    let pattern = if opts.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .build()
        .with_context(|| format!("invalid search pattern `{}`", opts.query))
}

/// Matches the capitalization style of `source` (`ALLCAPS`, `Titlecase`, `lowercase`) onto `replacement`.
pub fn apply_preserved_case(source: &str, replacement: &str) -> String {
    let alpha_chars: Vec<char> = source.chars().filter(|c| c.is_alphabetic()).collect();
    if alpha_chars.is_empty() {
        return replacement.to_string();
    }
    if alpha_chars.iter().all(|c| c.is_uppercase()) {
        return replacement.to_uppercase();
    }
    if alpha_chars.iter().all(|c| c.is_lowercase()) {
        return replacement.to_lowercase();
    }
    if alpha_chars[0].is_uppercase() && alpha_chars[1..].iter().all(|c| c.is_lowercase()) {
        let mut chars = replacement.chars();
        return match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
            None => String::new(),
        };
    }
    replacement.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_case_and_whole_word_replace_all_work_on_rope_buffer() {
        let mut buf = TextBuffer::from_str_content(
            "let foo = Foo::new(FOO, foobar);\nlet second = foo + 1;\n",
        );
        let mut state = FindReplaceState::default();
        state.options = FindReplaceOptions {
            query: "foo".into(),
            replacement: "bar".into(),
            use_regex: false,
            case_sensitive: false,
            whole_word: true,
            preserve_case: true,
        };

        assert_eq!(state.refresh_matches(&buf), 4);
        let replaced = state.replace_all(&mut buf);
        assert_eq!(replaced, 4);
        assert_eq!(
            buf.to_string_content(),
            "let bar = Bar::new(BAR, foobar);\nlet second = bar + 1;\n"
        );
    }

    #[test]
    fn regex_capture_substitution_and_navigation_work() {
        let mut buf = TextBuffer::from_str_content("fn get_alpha() {}\nfn get_beta() {}\n");
        let mut state = FindReplaceState::default();
        state.options = FindReplaceOptions {
            query: r"fn get_(\w+)\(\)".into(),
            replacement: "fn fetch_$1()".into(),
            use_regex: true,
            case_sensitive: true,
            whole_word: false,
            preserve_case: false,
        };

        assert_eq!(state.refresh_matches(&buf), 2);
        assert_eq!(state.active_index, Some(0));
        assert_eq!(state.next_match().unwrap().line, 1);
        assert!(state.replace_current(&mut buf));
        assert_eq!(
            buf.to_string_content(),
            "fn get_alpha() {}\nfn fetch_beta() {}\n"
        );
    }
}
