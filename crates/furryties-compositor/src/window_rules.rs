//! TOML-configurable window rule engine (`~/.config/furryties/rules.toml`) for
//! `furryties-compositor`.
//!
//! Matches `app_id` and `title` patterns (supporting `*` / `?` globs and `^` / `$`
//! anchors) to force floating mode, assign initial workspaces (`1..=9`), override
//! window opacity or Liquid Glass presets, enforce minimum dimensions, or center
//! floating dialogs automatically.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Single declarative window rule parsed from `[[rule]]` blocks in `rules.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowRule {
    pub name: String,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub floating: Option<bool>,
    pub workspace: Option<u8>,
    pub opacity: Option<f32>,
    pub glass_preset: Option<String>,
    pub min_width: Option<u32>,
    pub min_height: Option<u32>,
    pub center: Option<bool>,
}

impl WindowRule {
    /// Returns `true` if every configured matcher (`app_id`, `title`) matches the window.
    pub fn matches(&self, app_id: &str, title: &str) -> bool {
        let app_ok = match &self.app_id {
            Some(pat) => pattern_matches(pat, app_id),
            None => true,
        };
        let title_ok = match &self.title {
            Some(pat) => pattern_matches(pat, title),
            None => true,
        };
        app_ok && title_ok && (self.app_id.is_some() || self.title.is_some())
    }
}

/// Merged effect computed by evaluating all matching [`WindowRule`] entries in order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ResolvedWindowEffect {
    pub matched_rules: Vec<String>,
    pub floating: Option<bool>,
    pub workspace: Option<u8>,
    pub opacity: Option<f32>,
    pub glass_preset: Option<String>,
    pub min_width: Option<u32>,
    pub min_height: Option<u32>,
    pub center: bool,
}

/// Declarative rule evaluator managing user & built-in FurrytiesOS window rules.
#[derive(Debug, Clone, Default)]
pub struct WindowRuleEngine {
    pub rules: Vec<WindowRule>,
}

impl WindowRuleEngine {
    /// Constructs an engine seeded with sensible FurrytiesOS defaults (floating dialogs,
    /// settings, file pickers, and Picture-in-Picture overlays).
    pub fn with_defaults() -> Self {
        Self {
            rules: vec![
                WindowRule {
                    name: "furryties-settings-float".into(),
                    app_id: Some("furryties-settings".into()),
                    title: None,
                    floating: Some(true),
                    workspace: None,
                    opacity: Some(0.96),
                    glass_preset: Some("frosted".into()),
                    min_width: Some(860),
                    min_height: Some(580),
                    center: Some(true),
                },
                WindowRule {
                    name: "picture-in-picture".into(),
                    app_id: None,
                    title: Some("*Picture-in-Picture*".into()),
                    floating: Some(true),
                    workspace: None,
                    opacity: Some(1.0),
                    glass_preset: None,
                    min_width: Some(360),
                    min_height: Some(200),
                    center: Some(false),
                },
                WindowRule {
                    name: "file-dialog-float".into(),
                    app_id: None,
                    title: Some("*Open File*".into()),
                    floating: Some(true),
                    workspace: None,
                    opacity: Some(0.98),
                    glass_preset: Some("liquid-clear".into()),
                    min_width: Some(640),
                    min_height: Some(420),
                    center: Some(true),
                },
            ],
        }
    }

    /// Resolves `~/.config/furryties/rules.toml`.
    pub fn default_config_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("furryties").join("rules.toml")
    }

    /// Loads rules from `path` if present, otherwise returns [`Self::with_defaults`].
    pub fn load_or_default(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => match parse_rules_toml(&raw) {
                Ok(rules) if !rules.is_empty() => Self { rules },
                _ => Self::with_defaults(),
            },
            Err(_) => Self::with_defaults(),
        }
    }

    /// Writes the active rule table out to `path` in `[[rule]]` TOML format.
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let content = serialize_rules_toml(&self.rules);
        std::fs::write(path, content)
            .with_context(|| format!("failed to write rules to {}", path.display()))
    }

    /// Evaluates every matching rule in order; later rules override earlier fields.
    pub fn evaluate(&self, app_id: &str, title: &str) -> ResolvedWindowEffect {
        let mut eff = ResolvedWindowEffect::default();
        for rule in &self.rules {
            if !rule.matches(app_id, title) {
                continue;
            }
            eff.matched_rules.push(rule.name.clone());
            if let Some(f) = rule.floating {
                eff.floating = Some(f);
            }
            if let Some(ws) = rule.workspace.filter(|ws| (1..=9).contains(ws)) {
                eff.workspace = Some(ws);
            }
            if let Some(op) = rule.opacity {
                eff.opacity = Some(op.clamp(0.1, 1.0));
            }
            if let Some(ref preset) = rule.glass_preset {
                eff.glass_preset = Some(preset.clone());
            }
            if let Some(mw) = rule.min_width {
                eff.min_width = Some(mw.max(64));
            }
            if let Some(mh) = rule.min_height {
                eff.min_height = Some(mh.max(64));
            }
            if let Some(c) = rule.center {
                eff.center = c;
            }
        }
        eff
    }
}

/// Case-insensitive glob/anchor matcher supporting `*`, `?`, leading `^`, and trailing `$`.
pub fn pattern_matches(pattern: &str, text: &str) -> bool {
    let raw = pattern.trim();
    if raw.is_empty() {
        return false;
    }
    let anchored_start = raw.starts_with('^');
    let anchored_end = raw.ends_with('$');
    let without_prefix = raw.strip_prefix('^').unwrap_or(raw);
    let inner = without_prefix.strip_suffix('$').unwrap_or(without_prefix);

    let p = inner.to_ascii_lowercase();
    let t = text.to_ascii_lowercase();

    if p.contains('*') || p.contains('?') {
        let effective = match (anchored_start, anchored_end) {
            (true, true) => p,
            (true, false) => format!("{p}*"),
            (false, true) => format!("*{p}"),
            (false, false) => p,
        };
        glob_match(&effective, &t)
    } else {
        match (anchored_start, anchored_end) {
            (true, true) => t == p,
            (true, false) => t.starts_with(&p),
            (false, true) => t.ends_with(&p),
            (false, false) => t == p,
        }
    }
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Zero-dependency parser for `[[rule]]` TOML files (`rules.toml`).
pub fn parse_rules_toml(input: &str) -> Result<Vec<WindowRule>> {
    let mut rules = Vec::new();
    let mut current: Option<WindowRule> = None;

    for (line_no, raw_line) in input.lines().enumerate() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[rule]]" {
            if let Some(rule) = current.take() {
                rules.push(rule);
            }
            current = Some(WindowRule {
                name: format!("rule-{}", rules.len() + 1),
                app_id: None,
                title: None,
                floating: None,
                workspace: None,
                opacity: None,
                glass_preset: None,
                min_width: None,
                min_height: None,
                center: None,
            });
            continue;
        }

        let Some((k, v)) = line.split_once('=') else {
            anyhow::bail!("rules.toml syntax error on line {}: expected `key = value`", line_no + 1);
        };
        let rule = current.as_mut().ok_or_else(|| {
            anyhow::anyhow!(
                "rules.toml line {} defines key outside of a [[rule]] table",
                line_no + 1
            )
        })?;
        let key = k.trim();
        let val = v.trim();
        match key {
            "name" => rule.name = parse_toml_string(val, line_no + 1)?,
            "app_id" => rule.app_id = Some(parse_toml_string(val, line_no + 1)?),
            "title" => rule.title = Some(parse_toml_string(val, line_no + 1)?),
            "floating" => rule.floating = Some(parse_toml_bool(val, line_no + 1)?),
            "workspace" => {
                let ws: u8 = val
                    .parse()
                    .with_context(|| format!("invalid workspace integer on line {}", line_no + 1))?;
                if !(1..=9).contains(&ws) {
                    anyhow::bail!("workspace must be 1..=9 on line {}", line_no + 1);
                }
                rule.workspace = Some(ws);
            }
            "opacity" => {
                let op: f32 = val
                    .parse()
                    .with_context(|| format!("invalid opacity float on line {}", line_no + 1))?;
                rule.opacity = Some(op.clamp(0.1, 1.0));
            }
            "glass_preset" => rule.glass_preset = Some(parse_toml_string(val, line_no + 1)?),
            "min_width" => {
                let w: u32 = val
                    .parse()
                    .with_context(|| format!("invalid min_width on line {}", line_no + 1))?;
                rule.min_width = Some(w);
            }
            "min_height" => {
                let h: u32 = val
                    .parse()
                    .with_context(|| format!("invalid min_height on line {}", line_no + 1))?;
                rule.min_height = Some(h);
            }
            "center" => rule.center = Some(parse_toml_bool(val, line_no + 1)?),
            unknown => {
                anyhow::bail!("unknown window rule key `{unknown}` on line {}", line_no + 1);
            }
        }
    }

    if let Some(rule) = current.take() {
        rules.push(rule);
    }
    Ok(rules)
}

/// Serializes window rules into canonical `[[rule]]` TOML text.
pub fn serialize_rules_toml(rules: &[WindowRule]) -> String {
    let mut out = String::from("# FurrytiesOS Compositor Window Rules\n\n");
    for rule in rules {
        out.push_str("[[rule]]\n");
        out.push_str(&format!("name = \"{}\"\n", escape_toml_str(&rule.name)));
        if let Some(ref app_id) = rule.app_id {
            out.push_str(&format!("app_id = \"{}\"\n", escape_toml_str(app_id)));
        }
        if let Some(ref title) = rule.title {
            out.push_str(&format!("title = \"{}\"\n", escape_toml_str(title)));
        }
        if let Some(floating) = rule.floating {
            out.push_str(&format!("floating = {floating}\n"));
        }
        if let Some(ws) = rule.workspace {
            out.push_str(&format!("workspace = {ws}\n"));
        }
        if let Some(op) = rule.opacity {
            out.push_str(&format!("opacity = {op:.2}\n"));
        }
        if let Some(ref preset) = rule.glass_preset {
            out.push_str(&format!("glass_preset = \"{}\"\n", escape_toml_str(preset)));
        }
        if let Some(mw) = rule.min_width {
            out.push_str(&format!("min_width = {mw}\n"));
        }
        if let Some(mh) = rule.min_height {
            out.push_str(&format!("min_height = {mh}\n"));
        }
        if let Some(center) = rule.center {
            out.push_str(&format!("center = {center}\n"));
        }
        out.push('\n');
    }
    out
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_string(val: &str, line_no: usize) -> Result<String> {
    let trimmed = val.trim();
    if !(trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2) {
        anyhow::bail!("expected quoted string on line {line_no}, got `{trimmed}`");
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    Ok(inner.replace("\\\"", "\"").replace("\\\\", "\\"))
}

fn parse_toml_bool(val: &str, line_no: usize) -> Result<bool> {
    match val.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => anyhow::bail!("expected boolean on line {line_no}, got `{other}`"),
    }
}

fn escape_toml_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_roundtrip_and_priority_merge_work() {
        let toml = r#"
# User rules
[[rule]]
name = "code-workspace"
app_id = "furryties-*"
workspace = 2
opacity = 0.94

[[rule]]
name = "code-override"
app_id = "^furryties-code$"
floating = true
glass_preset = "obsidian"
min_width = 1100
min_height = 700
center = true
"#;
        let parsed = parse_rules_toml(toml).unwrap();
        assert_eq!(parsed.len(), 2);

        let serialized = serialize_rules_toml(&parsed);
        let reparsed = parse_rules_toml(&serialized).unwrap();
        assert_eq!(parsed, reparsed);

        let engine = WindowRuleEngine { rules: reparsed };
        let eff = engine.evaluate("furryties-code", "main.rs — Furryties Code");
        assert_eq!(eff.matched_rules, vec!["code-workspace", "code-override"]);
        assert_eq!(eff.workspace, Some(2));
        assert_eq!(eff.floating, Some(true));
        assert_eq!(eff.glass_preset.as_deref(), Some("obsidian"));
        assert_eq!(eff.min_width, Some(1100));
        assert!(eff.center);
    }

    #[test]
    fn pattern_matcher_supports_globs_and_anchors() {
        assert!(pattern_matches("*Picture-in-Picture*", "Firefox - Picture-in-Picture"));
        assert!(pattern_matches("^furryties-term", "furryties-term-nightly"));
        assert!(!pattern_matches("^furryties-term$", "furryties-term-nightly"));
        assert!(pattern_matches("dialog-?0", "dialog-40"));
        assert!(!pattern_matches("dialog-?0", "dialog-400"));
    }
}
