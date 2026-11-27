//! `Super+Space` fuzzy application launcher indexing `/usr/share/applications/*.desktop`,
//! with an inline arithmetic expression evaluator and clipboard history.

use std::fs;
use std::path::Path;

/// A parsed freedesktop `.desktop` application entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub comment: String,
}

/// Fuzzy launcher state.
#[derive(Debug, Default)]
pub struct Launcher {
    pub visible: bool,
    pub query: String,
    pub entries: Vec<DesktopEntry>,
    pub clipboard_history: Vec<String>,
}

impl Launcher {
    pub fn new() -> Self {
        let mut l = Self::default();
        l.index_applications(Path::new("/usr/share/applications"));
        l
    }

    pub fn index_applications(&mut self, dir: &Path) {
        self.entries.clear();
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                if let Some(parsed) = parse_desktop_file(&content) {
                    self.entries.push(parsed);
                }
            }
        }
        self.entries.sort_by(|a, b| a.name.cmp(&b.name));
    }

    /// Returns ranked application matches for `self.query`.
    pub fn search(&self) -> Vec<&DesktopEntry> {
        let q = self.query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.entries.iter().take(12).collect();
        }
        let mut scored: Vec<(i32, &DesktopEntry)> = self
            .entries
            .iter()
            .filter_map(|e| fuzzy_score(&q, &e.name.to_ascii_lowercase()).map(|s| (s, e)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.into_iter().take(12).map(|(_, e)| e).collect()
    }

    /// Evaluates simple inline arithmetic expressions (e.g. `2 + 3 * 4`, `(10 - 2) / 4`).
    pub fn eval_math(&self) -> Option<f64> {
        eval_expr(self.query.trim())
    }
}

pub fn parse_desktop_file(content: &str) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut comment = String::new();
    let mut no_display = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = trimmed.strip_prefix("Name=") {
            if name.is_none() {
                name = Some(v.to_string());
            }
        } else if let Some(v) = trimmed.strip_prefix("Exec=") {
            exec = Some(v.split_whitespace().next().unwrap_or(v).to_string());
        } else if let Some(v) = trimmed.strip_prefix("Comment=") {
            comment = v.to_string();
        } else if trimmed == "NoDisplay=true" {
            no_display = true;
        }
    }

    if no_display {
        return None;
    }
    Some(DesktopEntry {
        name: name?,
        exec: exec?,
        comment,
    })
}

fn fuzzy_score(needle: &str, haystack: &str) -> Option<i32> {
    if haystack.starts_with(needle) {
        return Some(1000 - haystack.len() as i32);
    }
    if haystack.contains(needle) {
        return Some(500 - haystack.len() as i32);
    }
    let mut score = 0i32;
    let mut h_chars = haystack.chars();
    for nc in needle.chars() {
        let mut found = false;
        for hc in h_chars.by_ref() {
            if hc == nc {
                score += 10;
                found = true;
                break;
            }
            score -= 1;
        }
        if !found {
            return None;
        }
    }
    Some(score)
}

/// Recursive-descent arithmetic evaluator supporting `+`, `-`, `*`, `/`, and parentheses.
pub fn eval_expr(input: &str) -> Option<f64> {
    if input.is_empty()
        || !input
            .chars()
            .all(|c| c.is_ascii_digit() || "+-*/(). ".contains(c))
    {
        return None;
    }
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    let val = parse_add_sub(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_add_sub(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_mul_div(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs += parse_mul_div(b, pos)?;
            }
            b'-' => {
                *pos += 1;
                lhs -= parse_mul_div(b, pos)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul_div(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_atom(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs *= parse_atom(b, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_atom(b, pos)?;
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs /= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_atom(b: &[u8], pos: &mut usize) -> Option<f64> {
    skip_ws(b, pos);
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add_sub(b, pos)?;
        skip_ws(b, pos);
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }
    let start = *pos;
    if b[*pos] == b'-' {
        *pos += 1;
    }
    while *pos < b.len() && (b[*pos].is_ascii_digit() || b[*pos] == b'.') {
        *pos += 1;
    }
    let slice = std::str::from_utf8(&b[start..*pos]).ok()?;
    slice.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math_and_parses_desktop_file() {
        assert_eq!(eval_expr("(2 + 3) * 4"), Some(20.0));
        let desktop = "[Desktop Entry]\nName=Onyx Terminal\nExec=onyx-term %U\nComment=GPU Terminal\n";
        let entry = parse_desktop_file(desktop).unwrap();
        assert_eq!(entry.name, "Onyx Terminal");
        assert_eq!(entry.exec, "onyx-term");
    }
}
