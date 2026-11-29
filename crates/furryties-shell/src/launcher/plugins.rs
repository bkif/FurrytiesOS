//! Prefix-triggered launcher plugins (`>` system commands, `@` window switcher,
//! `:` symbols/emoji, `/` path jump, `=` math/units, `cb ` clipboard history).

use crate::launcher::fuzzy::fuzzy_match;
use furryties_ipc::types::{PerformanceProfile, WorkspaceSnapshot};

/// High-level action produced when activating a plugin result row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginAction {
    SwitchProfile(PerformanceProfile),
    LockSession,
    ToggleDarkMode,
    ToggleControlCenter,
    FocusWindow { window_id: u64, workspace_id: u8 },
    CopyText(String),
    OpenPath(String),
    SpawnApp(String),
}

/// A single row returned by a launcher plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHit {
    pub title: String,
    pub subtitle: String,
    pub badge: &'static str,
    pub score: i32,
    pub action: PluginAction,
}

/// Evaluates `>` system command plugin queries.
pub fn query_system_commands(subquery: &str) -> Vec<PluginHit> {
    let commands: &[(&str, &str, PluginAction)] = &[
        ("Switch to Gaming Mode", "Apply Gaming governor, GPU boost, and VRR", PluginAction::SwitchProfile(PerformanceProfile::Gaming)),
        ("Switch to Dev-IA Mode", "Balanced CPU + local LLM VRAM profile", PluginAction::SwitchProfile(PerformanceProfile::DevAi)),
        ("Switch to Silent Mode", "Powersave governor & quiet fan curve", PluginAction::SwitchProfile(PerformanceProfile::Silent)),
        ("Lock Screen", "Engage ext-session-lock-v1 Liquid Glass lockscreen", PluginAction::LockSession),
        ("Toggle Dark / Light Theme", "Recompute Material You 3 HCT palette", PluginAction::ToggleDarkMode),
        ("Open Control Center", "Wi-Fi, Bluetooth, PipeWire audio, and Glass tuning", PluginAction::ToggleControlCenter),
        ("Open Furryties Settings", "Launch full system settings app", PluginAction::SpawnApp("furryties-settings".into())),
        ("Open Furryties AI", "Launch local Ollama AI assistant", PluginAction::SpawnApp("furryties-ai".into())),
        ("Open Package Manager", "Launch furryties-pkg (Pacman + AUR)", PluginAction::SpawnApp("furryties-pkg".into())),
    ];

    let q = subquery.trim();
    let mut hits = Vec::new();
    for (title, subtitle, action) in commands {
        if q.is_empty() {
            hits.push(PluginHit {
                title: (*title).into(),
                subtitle: (*subtitle).into(),
                badge: "CMD",
                score: 100,
                action: action.clone(),
            });
        } else if let Some(m) = fuzzy_match(q, title).or_else(|| fuzzy_match(q, subtitle)) {
            hits.push(PluginHit {
                title: (*title).into(),
                subtitle: (*subtitle).into(),
                badge: "CMD",
                score: m.score + 100,
                action: action.clone(),
            });
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score));
    hits
}

/// Evaluates `@` open-window switcher plugin queries across all workspaces.
pub fn query_open_windows(subquery: &str, workspaces: &[WorkspaceSnapshot]) -> Vec<PluginHit> {
    let q = subquery.trim();
    let mut hits = Vec::new();
    for ws in workspaces {
        for win in &ws.windows {
            let haystack = format!("{} {}", win.app_id, win.title);
            let score = if q.is_empty() {
                Some(if win.focused { 120 } else { 80 })
            } else {
                fuzzy_match(q, &haystack).map(|m| m.score + 90)
            };
            if let Some(s) = score {
                hits.push(PluginHit {
                    title: win.title.clone(),
                    subtitle: format!("Workspace {} · {}", ws.id, win.app_id),
                    badge: "WIN",
                    score: s,
                    action: PluginAction::FocusWindow {
                        window_id: win.id,
                        workspace_id: ws.id,
                    },
                });
            }
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score));
    hits
}

/// Evaluates `:` quick symbol & technical glyph picker.
pub fn query_symbols(subquery: &str) -> Vec<PluginHit> {
    const SYMBOLS: &[(&str, &str)] = &[
        ("→", "right arrow"),
        ("←", "left arrow"),
        ("λ", "lambda"),
        ("π", "pi math"),
        ("Δ", "delta change"),
        ("≠", "not equal"),
        ("≤", "less than or equal"),
        ("≥", "greater than or equal"),
        ("°", "degree temperature"),
        ("✓", "check mark ok"),
        ("✗", "cross mark fail"),
        ("★", "star favorite"),
        ("⌘", "command super"),
        ("©", "copyright"),
        ("™", "trademark"),
        ("CHF", "swiss franc currency"),
    ];
    let q = subquery.trim();
    let mut hits = Vec::new();
    for (glyph, desc) in SYMBOLS {
        let score = if q.is_empty() {
            Some(50)
        } else {
            fuzzy_match(q, desc).map(|m| m.score + 60)
        };
        if let Some(s) = score {
            hits.push(PluginHit {
                title: format!("{glyph}  {desc}"),
                subtitle: "Copy symbol to clipboard".into(),
                badge: "SYM",
                score: s,
                action: PluginAction::CopyText((*glyph).into()),
            });
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score));
    hits
}

/// Evaluates `/` quick filesystem path jump queries.
pub fn query_path_jump(path_query: &str) -> Vec<PluginHit> {
    let trimmed = path_query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    vec![PluginHit {
        title: format!("Open {trimmed}"),
        subtitle: "Open path in Furryties Files".into(),
        badge: "PATH",
        score: 140,
        action: PluginAction::OpenPath(trimmed.to_string()),
    }]
}
