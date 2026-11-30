//! `OSC 8` explicit hyperlink registry & implicit URL / compiler file-path
//! (`src/main.rs:42:10`) detector for `furryties-term`.
//!
//! Supports:
//! - Full `OSC 8 ; params ; uri` open/close sequence parsing with `id=...`
//!   multi-span link grouping and URI scheme security allowlisting
//! - Implicit `https://`, `http://`, `file://`, and Rust/GCC/TypeScript
//!   `path/to/file.ext:line[:col]` match extraction over visible terminal rows
//! - Safe click dispatch (`xdg-open` for URLs, `furryties-code --goto` for local
//!   source code line/column targets)

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Origin of a detected clickable span in the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HyperlinkOrigin {
    /// Emitted explicitly by a program via `\x1b]8;params;uri\x1b\\`.
    Osc8,
    /// Detected automatically by regex scanning visible terminal text.
    ImplicitUrl,
    /// Local source file reference like `crates/furryties-term/src/pty.rs:88:12`.
    ImplicitFileLocation,
}

/// Clickable link target resolved when the user Ctrl+Clicks a cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HyperlinkAction {
    OpenExternalUrl(String),
    OpenEditorLocation {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
    },
}

impl HyperlinkAction {
    /// Converts the link action into a safe process argv without invoking a shell.
    pub fn to_command_argv(&self) -> Vec<String> {
        match self {
            Self::OpenExternalUrl(url) => vec!["xdg-open".into(), url.clone()],
            Self::OpenEditorLocation { path, line, column } => {
                let target = match (line, column) {
                    (Some(l), Some(c)) => format!("{path}:{l}:{c}"),
                    (Some(l), None) => format!("{path}:{l}"),
                    _ => path.clone(),
                };
                vec!["furryties-code".into(), "--goto".into(), target]
            }
        }
    }
}

/// Active `OSC 8` hyperlink metadata attached to terminal cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Osc8Link {
    pub handle: u32,
    pub explicit_id: Option<String>,
    pub uri: String,
    pub params: HashMap<String, String>,
}

/// One clickable horizontal cell span on a terminal row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HyperlinkSpan {
    pub row: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub origin: HyperlinkOrigin,
    pub group_id: Option<String>,
    pub uri: String,
    pub action: HyperlinkAction,
}

impl HyperlinkSpan {
    pub fn contains_cell(&self, row: usize, col: usize) -> bool {
        self.row == row && col >= self.start_col && col < self.end_col
    }
}

/// Stateful `OSC 8` parser and active hyperlink table for a terminal pane.
#[derive(Debug, Clone, Default)]
pub struct HyperlinkRegistry {
    next_handle: u32,
    active_handle: Option<u32>,
    links: HashMap<u32, Osc8Link>,
    pub hovered_span: Option<HyperlinkSpan>,
}

impl HyperlinkRegistry {
    pub fn new() -> Self {
        Self {
            next_handle: 1,
            active_handle: None,
            links: HashMap::new(),
            hovered_span: None,
        }
    }

    /// Processes an `OSC 8` parameter payload (`params` and `uri` segments after `8;`).
    /// An empty `uri` closes the active hyperlink. Returns the active handle if opened.
    pub fn handle_osc8(&mut self, params_raw: &str, uri_raw: &str) -> Option<u32> {
        let uri = uri_raw.trim();
        if uri.is_empty() {
            self.active_handle = None;
            return None;
        }
        if !is_safe_hyperlink_uri(uri) {
            self.active_handle = None;
            return None;
        }

        let mut params = HashMap::new();
        for pair in params_raw.split(':').filter(|p| !p.is_empty()) {
            if let Some((k, v)) = pair.split_once('=') {
                params.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        let explicit_id = params.get("id").cloned();

        // Reuse existing handle if an identical explicit_id + uri already exists
        if let Some(ref eid) = explicit_id {
            if let Some((&existing_handle, _)) = self
                .links
                .iter()
                .find(|(_, l)| l.explicit_id.as_deref() == Some(eid.as_str()) && l.uri == uri)
            {
                self.active_handle = Some(existing_handle);
                return self.active_handle;
            }
        }

        let handle = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        self.links.insert(
            handle,
            Osc8Link {
                handle,
                explicit_id,
                uri: uri.to_string(),
                params,
            },
        );
        self.active_handle = Some(handle);
        self.active_handle
    }

    pub fn active_handle(&self) -> Option<u32> {
        self.active_handle
    }

    pub fn get(&self, handle: u32) -> Option<&Osc8Link> {
        self.links.get(&handle)
    }

    /// Resolves a stored `OSC 8` handle into a safe click action.
    pub fn resolve_handle_action(&self, handle: u32) -> Option<HyperlinkAction> {
        let link = self.links.get(&handle)?;
        classify_uri_action(&link.uri)
    }
}

/// Validates that a URI uses an allowlisted safe scheme (blocks `javascript:`, `data:`, etc.).
pub fn is_safe_hyperlink_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("file://")
        || lower.starts_with("mailto:")
}

/// Converts a validated URI into either an external browser open or local editor jump.
pub fn classify_uri_action(uri: &str) -> Option<HyperlinkAction> {
    if !is_safe_hyperlink_uri(uri) {
        return None;
    }
    if let Some(rest) = uri.strip_prefix("file://") {
        let path_part = if let Some(idx) = rest.find('/') {
            &rest[idx..]
        } else {
            rest
        };
        let decoded = percent_decode_path(path_part);
        return Some(HyperlinkAction::OpenEditorLocation {
            path: decoded,
            line: None,
            column: None,
        });
    }
    Some(HyperlinkAction::OpenExternalUrl(uri.to_string()))
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:https?|file)://[^\s<>"'`\)\]\}]+"#).expect("valid URL regex")
    })
}

fn file_loc_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?:^|[\s\(\['"])((?:\.{0,2}/)?[A-Za-z0-9_.\-/]+\.[A-Za-z0-9]{1,8}):(\d+)(?::(\d+))?"#,
        )
        .expect("valid file location regex")
    })
}

/// Scans a single terminal row for implicit URLs and `file.rs:line:col` compiler references.
pub fn scan_row_implicit_links(row: usize, line_text: &str) -> Vec<HyperlinkSpan> {
    let mut spans = Vec::new();

    for mat in url_regex().find_iter(line_text) {
        let raw = mat.as_str().trim_end_matches(['.', ',', ';', ':']);
        if let Some(action) = classify_uri_action(raw) {
            let start_col = line_text[..mat.start()].chars().count();
            let end_col = start_col + raw.chars().count();
            spans.push(HyperlinkSpan {
                row,
                start_col,
                end_col,
                origin: HyperlinkOrigin::ImplicitUrl,
                group_id: None,
                uri: raw.to_string(),
                action,
            });
        }
    }

    for cap in file_loc_regex().captures_iter(line_text) {
        let Some(path_m) = cap.get(1) else { continue };
        let Some(line_m) = cap.get(2) else { continue };
        let col_m = cap.get(3);

        let full_start = path_m.start();
        let full_end = col_m.map_or(line_m.end(), |m| m.end());
        let start_col = line_text[..full_start].chars().count();
        let end_col = line_text[..full_end].chars().count();

        if spans.iter().any(|s| start_col < s.end_col && end_col > s.start_col) {
            continue;
        }

        let line = line_m.as_str().parse::<u32>().ok();
        let column = col_m.and_then(|m| m.as_str().parse::<u32>().ok());
        let path = path_m.as_str().to_string();
        let uri = line_text[full_start..full_end].to_string();

        spans.push(HyperlinkSpan {
            row,
            start_col,
            end_col,
            origin: HyperlinkOrigin::ImplicitFileLocation,
            group_id: None,
            uri,
            action: HyperlinkAction::OpenEditorLocation { path, line, column },
        });
    }

    spans.sort_by_key(|s| s.start_col);
    spans
}

/// Finds the clickable span under `(row, col)` if present.
pub fn hit_test_row_link(row: usize, col: usize, line_text: &str) -> Option<HyperlinkSpan> {
    scan_row_implicit_links(row, line_text)
        .into_iter()
        .find(|s| s.contains_cell(row, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc8_registry_groups_ids_and_blocks_unsafe_schemes() {
        let mut reg = HyperlinkRegistry::new();
        let h1 = reg
            .handle_osc8("id=doc42", "https://furryties.org/docs")
            .unwrap();
        let h2 = reg
            .handle_osc8("id=doc42", "https://furryties.org/docs")
            .unwrap();
        assert_eq!(h1, h2);
        assert_eq!(
            reg.resolve_handle_action(h1),
            Some(HyperlinkAction::OpenExternalUrl(
                "https://furryties.org/docs".into()
            ))
        );

        assert!(reg.handle_osc8("", "javascript:alert(1)").is_none());
        assert!(reg.active_handle().is_none());

        let file_h = reg
            .handle_osc8("", "file://localhost/home/user/my%20file.rs")
            .unwrap();
        assert_eq!(
            reg.resolve_handle_action(file_h),
            Some(HyperlinkAction::OpenEditorLocation {
                path: "/home/user/my file.rs".into(),
                line: None,
                column: None,
            })
        );
    }

    #[test]
    fn scans_urls_and_rustc_file_line_column_locations() {
        let line = "error --> crates/furryties-term/src/pty.rs:104:9 (see https://doc.rust-lang.org/std/)";
        let spans = scan_row_implicit_links(5, line);
        assert_eq!(spans.len(), 2);

        assert_eq!(
            spans[0].action,
            HyperlinkAction::OpenEditorLocation {
                path: "crates/furryties-term/src/pty.rs".into(),
                line: Some(104),
                column: Some(9),
            }
        );
        assert_eq!(
            spans[0].action.to_command_argv(),
            vec!["furryties-code", "--goto", "crates/furryties-term/src/pty.rs:104:9"]
        );

        assert_eq!(
            spans[1].action,
            HyperlinkAction::OpenExternalUrl("https://doc.rust-lang.org/std/".into())
        );
        assert!(hit_test_row_link(5, 15, line).is_some());
    }
}
