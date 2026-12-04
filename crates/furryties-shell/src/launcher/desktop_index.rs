//! Multi-directory FreeDesktop `.desktop` entry parser, XDG application indexer,
//! and frecency (frequency + recency) launcher ranking store.

use crate::dock::apps::sanitize_desktop_exec;
use crate::launcher::fuzzy::{fuzzy_match, FuzzyMatch};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Parsed FreeDesktop `.desktop` application entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub exec: String,
    pub icon: String,
    pub comment: String,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub terminal: bool,
    pub source_path: Option<PathBuf>,
}

/// Frecency usage record boosting frequently & recently launched apps.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LaunchRecord {
    pub count: u32,
    pub last_launch_seq: u64,
}

/// Ranked application match returned by [`DesktopIndex::search`].
#[derive(Debug, Clone)]
pub struct RankedDesktopHit<'a> {
    pub entry: &'a DesktopEntry,
    pub score: i32,
    pub match_indices: Vec<usize>,
}

/// Indexes XDG `.desktop` files across standard application directories.
#[derive(Debug, Default)]
pub struct DesktopIndex {
    pub entries: Vec<DesktopEntry>,
    pub usage: HashMap<String, LaunchRecord>,
    launch_seq: u64,
}

impl DesktopIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans system and user XDG application directories, deduplicating by desktop ID.
    pub fn scan_standard_dirs(&mut self) {
        let mut dirs_to_scan = vec![PathBuf::from("/usr/share/applications")];
        if let Some(data_dir) = dirs::data_local_dir() {
            dirs_to_scan.push(data_dir.join("applications"));
        }
        self.scan_dirs(&dirs_to_scan);
    }

    pub fn scan_dirs(&mut self, dirs: &[PathBuf]) {
        let mut by_id: HashMap<String, DesktopEntry> = HashMap::new();
        for dir in dirs {
            self.scan_single_dir(dir, &mut by_id);
        }
        let mut entries: Vec<DesktopEntry> = by_id.into_values().collect();
        entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        self.entries = entries;
    }

    fn scan_single_dir(&self, dir: &Path, out: &mut HashMap<String, DesktopEntry>) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("app")
                    .to_string();
                if let Some(mut parsed) = parse_desktop_file(&id, &content) {
                    parsed.source_path = Some(path);
                    out.insert(parsed.id.clone(), parsed);
                }
            }
        }
    }

    /// Injects built-in FurrytiesOS native entries when running in minimal/headless environments.
    pub fn ensure_furryties_defaults(&mut self) {
        let builtins = [
            ("furryties-term", "Furryties Terminal", "furryties-term", "GPU-accelerated terminal", &["System", "TerminalEmulator"][..]),
            ("furryties-files", "Furryties Files", "furryties-files", "Liquid Glass file manager", &["System", "FileManager"][..]),
            ("furryties-code", "Furryties Code", "furryties-code", "Native code editor", &["Development", "IDE"][..]),
            ("furryties-monitor", "Furryties Monitor", "furryties-monitor", "Hardware telemetry & process monitor", &["System", "Monitor"][..]),
            ("furryties-pkg", "Furryties Packages", "furryties-pkg", "Pacman & AUR package manager", &["System", "PackageManager"][..]),
            ("furryties-settings", "Furryties Settings", "furryties-settings", "System & Liquid Glass settings", &["Settings"][..]),
            ("furryties-ai", "Furryties AI", "furryties-ai", "Local Ollama AI assistant", &["Development", "Utility"][..]),
            ("firefox", "Firefox", "firefox", "Wayland Web Browser", &["Network", "WebBrowser"][..]),
            ("steam", "Steam", "steam", "PC Gaming & Proton Launcher", &["Game", "Amusement"][..]),
        ];
        for (id, name, exec, comment, cats) in builtins {
            if !self.entries.iter().any(|e| e.id == id) {
                self.entries.push(DesktopEntry {
                    id: id.into(),
                    name: name.into(),
                    generic_name: comment.into(),
                    exec: exec.into(),
                    icon: id.into(),
                    comment: comment.into(),
                    categories: cats.iter().map(|c| (*c).to_string()).collect(),
                    keywords: vec![id.into(), "furryties".into()],
                    terminal: false,
                    source_path: None,
                });
            }
        }
    }

    pub fn record_launch(&mut self, desktop_id: &str) {
        self.launch_seq += 1;
        let rec = self.usage.entry(desktop_id.to_string()).or_default();
        rec.count = rec.count.saturating_add(1);
        rec.last_launch_seq = self.launch_seq;
    }

    fn frecency_bonus(&self, desktop_id: &str) -> i32 {
        let Some(rec) = self.usage.get(desktop_id) else {
            return 0;
        };
        let freq = (rec.count.min(20) as i32) * 8;
        let age = self.launch_seq.saturating_sub(rec.last_launch_seq);
        let recency = if age == 0 {
            40
        } else if age <= 3 {
            24
        } else if age <= 10 {
            10
        } else {
            0
        };
        freq + recency
    }

    /// Searches indexed applications by name, generic name, comment, and keywords.
    pub fn search(&self, query: &str, limit: usize) -> Vec<RankedDesktopHit<'_>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut hits: Vec<RankedDesktopHit<'_>> = self
                .entries
                .iter()
                .map(|entry| RankedDesktopHit {
                    entry,
                    score: self.frecency_bonus(&entry.id),
                    match_indices: Vec::new(),
                })
                .collect();
            hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.entry.name.cmp(&b.entry.name)));
            hits.truncate(limit);
            return hits;
        }

        let mut hits = Vec::new();
        for entry in &self.entries {
            let best_name = fuzzy_match(trimmed, &entry.name);
            let best_extra = entry
                .keywords
                .iter()
                .chain(std::iter::once(&entry.generic_name))
                .chain(std::iter::once(&entry.comment))
                .filter_map(|s| fuzzy_match(trimmed, s))
                .max_by_key(|m| m.score);

            let combined: Option<FuzzyMatch> = match (best_name, best_extra) {
                (Some(n), Some(e)) => {
                    if n.score + 25 >= e.score {
                        Some(FuzzyMatch {
                            score: n.score + 25,
                            indices: n.indices,
                        })
                    } else {
                        Some(FuzzyMatch {
                            score: e.score,
                            indices: Vec::new(),
                        })
                    }
                }
                (Some(n), None) => Some(FuzzyMatch {
                    score: n.score + 25,
                    indices: n.indices,
                }),
                (None, Some(e)) => Some(FuzzyMatch {
                    score: e.score - 10,
                    indices: Vec::new(),
                }),
                (None, None) => None,
            };

            if let Some(m) = combined {
                hits.push(RankedDesktopHit {
                    entry,
                    score: m.score + self.frecency_bonus(&entry.id),
                    match_indices: m.indices,
                });
            }
        }

        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.entry.name.cmp(&b.entry.name)));
        hits.truncate(limit);
        hits
    }
}

/// Parses a FreeDesktop `.desktop` file string into a [`DesktopEntry`].
pub fn parse_desktop_file(id: &str, content: &str) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let mut name = None;
    let mut generic_name = String::new();
    let mut exec = None;
    let mut icon = String::new();
    let mut comment = String::new();
    let mut categories = Vec::new();
    let mut keywords = Vec::new();
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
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
        } else if let Some(v) = trimmed.strip_prefix("GenericName=") {
            if generic_name.is_empty() {
                generic_name = v.to_string();
            }
        } else if let Some(v) = trimmed.strip_prefix("Exec=") {
            exec = Some(sanitize_desktop_exec(v));
        } else if let Some(v) = trimmed.strip_prefix("Icon=") {
            icon = v.to_string();
        } else if let Some(v) = trimmed.strip_prefix("Comment=") {
            if comment.is_empty() {
                comment = v.to_string();
            }
        } else if let Some(v) = trimmed.strip_prefix("Categories=") {
            categories = v
                .split(';')
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        } else if let Some(v) = trimmed.strip_prefix("Keywords=") {
            keywords = v
                .split(';')
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        } else if trimmed == "Terminal=true" {
            terminal = true;
        } else if trimmed == "NoDisplay=true" {
            no_display = true;
        } else if trimmed == "Hidden=true" {
            hidden = true;
        }
    }

    if no_display || hidden {
        return None;
    }

    Some(DesktopEntry {
        id: id.to_string(),
        name: name?,
        generic_name,
        exec: exec?,
        icon,
        comment,
        categories,
        keywords,
        terminal,
        source_path: None,
    })
}
