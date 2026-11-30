//! Interactive `ch(fr)` keybind viewer, conflict detector, and TOML persistence
//! (`~/.config/furryties/keybinds.toml`) for `furryties-settings`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Modifier keys supported in FurrytiesOS shortcut chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum KeyModifier {
    Super,
    Ctrl,
    Alt,
    Shift,
}

impl KeyModifier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Super => "Super",
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
            Self::Shift => "Shift",
        }
    }
}

/// Normalized keyboard shortcut chord (e.g., `Super+Shift+R` or `Super+Return`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    pub modifiers: Vec<KeyModifier>,
    pub key: String,
}

impl KeyCombo {
    /// Parses a chord string like `"super+shift+r"` or `"Ctrl+Alt+Delete"` into canonical form.
    pub fn parse(raw: &str) -> Result<Self> {
        let mut mods = BTreeSet::new();
        let mut key_part: Option<String> = None;

        for token in raw.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            match token.to_ascii_lowercase().as_str() {
                "super" | "mod4" | "meta" | "logo" => {
                    mods.insert(KeyModifier::Super);
                }
                "ctrl" | "control" => {
                    mods.insert(KeyModifier::Ctrl);
                }
                "alt" | "mod1" => {
                    mods.insert(KeyModifier::Alt);
                }
                "shift" => {
                    mods.insert(KeyModifier::Shift);
                }
                other => {
                    if key_part.is_some() {
                        anyhow::bail!("shortcut `{raw}` specifies more than one primary key");
                    }
                    key_part = Some(normalize_key_name(other));
                }
            }
        }

        let key = key_part.ok_or_else(|| anyhow::anyhow!("shortcut `{raw}` is missing a key"))?;
        Ok(Self {
            modifiers: mods.into_iter().collect(),
            key,
        })
    }

    /// Formats the shortcut in deterministic canonical order (`Super+Ctrl+Alt+Shift+Key`).
    pub fn canonical(&self) -> String {
        let mut parts: Vec<&str> = self.modifiers.iter().map(|m| m.as_str()).collect();
        parts.push(self.key.as_str());
        parts.join("+")
    }
}

fn normalize_key_name(raw: &str) -> String {
    match raw {
        "return" | "enter" => "Return".into(),
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "escape" | "esc" => "Escape".into(),
        "print" | "printscreen" => "Print".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        other if other.len() == 1 => other.to_ascii_uppercase(),
        other => other.to_string(),
    }
}

/// One configurable keybind entry in `keybinds.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindEntry {
    pub id: String,
    pub category: String,
    pub description: String,
    pub combo: KeyCombo,
    pub action: String,
}

/// Duplicate shortcut conflict discovered across two or more bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindConflict {
    pub canonical_combo: String,
    pub conflicting_ids: Vec<String>,
}

/// Interactive `ch-fr` shortcut editor & conflict detector.
#[derive(Debug, Clone)]
pub struct KeybindEditor {
    pub layout: String,
    pub variant: String,
    pub entries: Vec<KeybindEntry>,
}

impl Default for KeybindEditor {
    fn default() -> Self {
        Self::default_ch_fr()
    }
}

impl KeybindEditor {
    /// Seeds the editor with the default FurrytiesOS Swiss-French `ch(fr)` bindings from `README.md`.
    pub fn default_ch_fr() -> Self {
        let defs = [
            ("launch-term", "Apps", "Open Furryties Terminal", "Super+Return", "spawn:furryties-term"),
            ("launcher", "Shell", "Open Application Launcher", "Super+Space", "compositor:toggle_launcher"),
            ("close-win", "Window", "Close Focused Window", "Super+Q", "compositor:close_focused"),
            ("fullscreen", "Window", "Toggle Fullscreen", "Super+F", "compositor:toggle_fullscreen"),
            ("floating", "Window", "Toggle Floating", "Super+V", "compositor:toggle_floating"),
            ("overview", "Workspace", "Toggle Window Overview", "Super+Tab", "compositor:toggle_overview"),
            ("lock", "Session", "Lock Session", "Super+L", "compositor:lock_session"),
            ("reload", "System", "Reload Compositor Config", "Super+Shift+R", "compositor:reload_config"),
            ("screenshot-full", "Capture", "Capture Full Screen", "Print", "screenshot:full"),
            ("screenshot-region", "Capture", "Capture Interactive Region", "Super+Print", "screenshot:region"),
            ("ws-1", "Workspace", "Switch to Workspace 1", "Super+1", "workspace:switch:1"),
            ("ws-2", "Workspace", "Switch to Workspace 2", "Super+2", "workspace:switch:2"),
        ];
        let entries = defs
            .into_iter()
            .map(|(id, category, description, chord, action)| KeybindEntry {
                id: id.into(),
                category: category.into(),
                description: description.into(),
                combo: KeyCombo::parse(chord).expect("valid built-in chord"),
                action: action.into(),
            })
            .collect();

        Self {
            layout: "ch".into(),
            variant: "fr".into(),
            entries,
        }
    }

    pub fn default_config_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("furryties").join("keybinds.toml")
    }

    /// Loads custom bindings from `path`, falling back to `ch(fr)` defaults if missing.
    pub fn load_or_default(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => match parse_keybinds_toml(&raw) {
                Ok(entries) if !entries.is_empty() => Self {
                    layout: "ch".into(),
                    variant: "fr".into(),
                    entries,
                },
                _ => Self::default_ch_fr(),
            },
            Err(_) => Self::default_ch_fr(),
        }
    }

    /// Saves the current keybind table to `path` as TOML.
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let body = serialize_keybinds_toml(&self.entries);
        std::fs::write(path, body)
            .with_context(|| format!("failed to write keybinds to {}", path.display()))
    }

    /// Scans all entries for duplicate canonical shortcuts.
    pub fn detect_conflicts(&self) -> Vec<KeybindConflict> {
        let mut by_combo: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for entry in &self.entries {
            by_combo
                .entry(entry.combo.canonical())
                .or_default()
                .push(entry.id.clone());
        }
        by_combo
            .into_iter()
            .filter(|(_, ids)| ids.len() > 1)
            .map(|(canonical_combo, conflicting_ids)| KeybindConflict {
                canonical_combo,
                conflicting_ids,
            })
            .collect()
    }

    /// Rebinds `id` to `new_chord`, returning an error if another entry already owns that shortcut.
    pub fn rebind(&mut self, id: &str, new_chord: &str) -> Result<()> {
        let parsed = KeyCombo::parse(new_chord)?;
        let canon = parsed.canonical();
        if let Some(other) = self
            .entries
            .iter()
            .find(|e| e.id != id && e.combo.canonical() == canon)
        {
            anyhow::bail!(
                "shortcut `{canon}` conflicts with existing binding `{}` ({})",
                other.id,
                other.description
            );
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!("unknown keybind id `{id}`"))?;
        entry.combo = parsed;
        Ok(())
    }

    /// Filters bindings by substring across id, category, description, or chord.
    pub fn filter(&self, query: &str) -> Vec<&KeybindEntry> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.entries.iter().collect();
        }
        self.entries
            .iter()
            .filter(|e| {
                e.id.to_ascii_lowercase().contains(&q)
                    || e.category.to_ascii_lowercase().contains(&q)
                    || e.description.to_ascii_lowercase().contains(&q)
                    || e.combo.canonical().to_ascii_lowercase().contains(&q)
            })
            .collect()
    }
}

/// Parses `[[bind]]` tables from `~/.config/furryties/keybinds.toml`.
pub fn parse_keybinds_toml(input: &str) -> Result<Vec<KeybindEntry>> {
    let mut entries = Vec::new();
    let mut cur_id: Option<String> = None;
    let mut cur_cat = String::from("Custom");
    let mut cur_desc = String::new();
    let mut cur_combo: Option<String> = None;
    let mut cur_action: Option<String> = None;
    let mut in_section = false;

    let flush = |entries: &mut Vec<KeybindEntry>,
                 in_sec: bool,
                 id: Option<String>,
                 cat: &str,
                 desc: &str,
                 combo: Option<String>,
                 action: Option<String>|
     -> Result<()> {
        if !in_sec {
            return Ok(());
        }
        let chord = combo.ok_or_else(|| anyhow::anyhow!("[[bind]] block missing `combo`"))?;
        let act = action.ok_or_else(|| anyhow::anyhow!("[[bind]] block missing `action`"))?;
        let entry_id = id.unwrap_or_else(|| format!("bind-{}", entries.len() + 1));
        entries.push(KeybindEntry {
            id: entry_id,
            category: cat.to_string(),
            description: if desc.is_empty() {
                act.clone()
            } else {
                desc.to_string()
            },
            combo: KeyCombo::parse(&chord)?,
            action: act,
        });
        Ok(())
    };

    for (idx, raw) in input.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[bind]]" {
            flush(
                &mut entries,
                in_section,
                cur_id.take(),
                &cur_cat,
                &cur_desc,
                cur_combo.take(),
                cur_action.take(),
            )?;
            in_section = true;
            cur_cat = String::from("Custom");
            cur_desc.clear();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            anyhow::bail!("keybinds.toml syntax error on line {}", idx + 1);
        };
        if !in_section {
            anyhow::bail!("keybinds.toml line {} outside [[bind]]", idx + 1);
        }
        let val = unquote_toml(v.trim(), idx + 1)?;
        match k.trim() {
            "id" => cur_id = Some(val),
            "category" => cur_cat = val,
            "description" => cur_desc = val,
            "combo" => cur_combo = Some(val),
            "action" => cur_action = Some(val),
            other => anyhow::bail!("unknown keybind key `{other}` on line {}", idx + 1),
        }
    }

    flush(
        &mut entries,
        in_section,
        cur_id,
        &cur_cat,
        &cur_desc,
        cur_combo,
        cur_action,
    )?;
    Ok(entries)
}

/// Serializes [`KeybindEntry`] rows into canonical `[[bind]]` TOML text.
pub fn serialize_keybinds_toml(entries: &[KeybindEntry]) -> String {
    let mut out = String::from("# FurrytiesOS Swiss-French (ch-fr) Keybinds\n\n");
    for e in entries {
        out.push_str("[[bind]]\n");
        out.push_str(&format!("id = \"{}\"\n", escape_toml(&e.id)));
        out.push_str(&format!("category = \"{}\"\n", escape_toml(&e.category)));
        out.push_str(&format!(
            "description = \"{}\"\n",
            escape_toml(&e.description)
        ));
        out.push_str(&format!("combo = \"{}\"\n", escape_toml(&e.combo.canonical())));
        out.push_str(&format!("action = \"{}\"\n\n", escape_toml(&e.action)));
    }
    out
}

fn unquote_toml(s: &str, line: usize) -> Result<String> {
    if !(s.starts_with('"') && s.ends_with('"') && s.len() >= 2) {
        anyhow::bail!("expected quoted string on line {line}");
    }
    Ok(s[1..s.len() - 1]
        .replace("\\\"", "\"")
        .replace("\\\\", "\\"))
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ch_fr_binds_have_zero_conflicts_and_guard_rebind() {
        let mut editor = KeybindEditor::default_ch_fr();
        assert!(editor.detect_conflicts().is_empty());

        assert!(editor.rebind("launch-term", "super+q").is_err());

        editor.rebind("launch-term", "shift+super+return").unwrap();
        let updated = editor.entries.iter().find(|e| e.id == "launch-term").unwrap();
        assert_eq!(updated.combo.canonical(), "Super+Shift+Return");
        assert!(editor.detect_conflicts().is_empty());
    }

    #[test]
    fn keybinds_toml_roundtrips_and_detects_duplicates() {
        let mut editor = KeybindEditor::default_ch_fr();
        let serialized = serialize_keybinds_toml(&editor.entries);
        let reparsed = parse_keybinds_toml(&serialized).unwrap();
        assert_eq!(editor.entries, reparsed);

        editor.entries[1].combo = editor.entries[0].combo.clone();
        let conflicts = editor.detect_conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].conflicting_ids, vec!["launch-term", "launcher"]);
    }
}
