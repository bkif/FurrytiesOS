//! Spotlight / Command Palette modal widget with fuzzy subsequence scoring,
//! matched-character index tracking, recency boosting, and keyboard navigation.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};
use std::collections::HashMap;

/// Actionable command entry registered in [`CommandPalette`].
#[derive(Debug, Clone)]
pub struct PaletteCommand {
    pub id: String,
    pub title: String,
    pub category: String,
    pub shortcut: Option<String>,
    pub keywords: Vec<String>,
}

/// Ranked fuzzy match result returned by [`CommandPalette::results`].
#[derive(Debug, Clone)]
pub struct PaletteMatch {
    pub command_index: usize,
    pub score: i32,
    pub matched_indices: Vec<usize>,
}

/// Reusable Liquid Glass command palette / quick-switcher widget.
#[derive(Debug, Clone)]
pub struct CommandPalette {
    pub id: u64,
    pub open: bool,
    pub query: String,
    pub commands: Vec<PaletteCommand>,
    pub selected_index: usize,
    pub max_visible_results: usize,
    recency: HashMap<String, u32>,
    recency_clock: u32,
    open_spring: Spring1D,
}

impl CommandPalette {
    pub fn new(id: u64, commands: Vec<PaletteCommand>) -> Self {
        Self {
            id,
            open: false,
            query: String::new(),
            commands,
            selected_index: 0,
            max_visible_results: 8,
            recency: HashMap::new(),
            recency_clock: 1,
            open_spring: Spring1D::new(0.0, SpringConfig::SNAPPY),
        }
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open_palette();
        }
    }

    pub fn open_palette(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected_index = 0;
        self.open_spring.set_target(1.0);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.open_spring.set_target(0.0);
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected_index = 0;
    }

    /// Computes fuzzy-ranked results matching `self.query` with recency boost.
    pub fn results(&self) -> Vec<PaletteMatch> {
        let q = self.query.trim();
        let mut matches = Vec::new();

        for (idx, cmd) in self.commands.iter().enumerate() {
            let recency_bonus = self.recency.get(&cmd.id).copied().unwrap_or(0) as i32 * 4;
            if q.is_empty() {
                matches.push(PaletteMatch {
                    command_index: idx,
                    score: recency_bonus,
                    matched_indices: Vec::new(),
                });
                continue;
            }

            if let Some((base_score, indices)) = fuzzy_score(q, &cmd.title) {
                matches.push(PaletteMatch {
                    command_index: idx,
                    score: base_score + recency_bonus,
                    matched_indices: indices,
                });
            } else {
                let haystack = format!("{} {}", cmd.category, cmd.keywords.join(" "));
                if let Some((kw_score, _)) = fuzzy_score(q, &haystack) {
                    matches.push(PaletteMatch {
                        command_index: idx,
                        score: (kw_score / 2) + recency_bonus,
                        matched_indices: Vec::new(),
                    });
                }
            }
        }

        matches.sort_by(|a, b| b.score.cmp(&a.score).then(a.command_index.cmp(&b.command_index)));
        matches
    }

    pub fn move_selection(&mut self, delta: isize) {
        let count = self.results().len();
        if count == 0 {
            self.selected_index = 0;
            return;
        }
        self.selected_index = (self.selected_index as isize + delta).rem_euclid(count as isize) as usize;
    }

    /// Executes the currently highlighted command, boosting its recency and closing the palette.
    pub fn confirm_selected(&mut self) -> Option<String> {
        let res = self.results();
        let picked = res.get(self.selected_index)?;
        let cmd_id = self.commands[picked.command_index].id.clone();
        self.recency_clock = self.recency_clock.saturating_add(1);
        self.recency.insert(cmd_id.clone(), self.recency_clock);
        self.close();
        Some(cmd_id)
    }
}

/// Fuzzy subsequence scorer rewarding consecutive runs, word-boundary hits,
/// and prefix matches while returning matched character indices for highlighting.
pub fn fuzzy_score(query: &str, target: &str) -> Option<(i32, Vec<usize>)> {
    let q_chars: Vec<char> = query.to_ascii_lowercase().chars().collect();
    let t_chars: Vec<char> = target.chars().collect();
    if q_chars.is_empty() {
        return Some((0, Vec::new()));
    }
    let mut qi = 0usize;
    let mut indices = Vec::with_capacity(q_chars.len());
    let mut score = 0i32;
    let mut consecutive = 0i32;

    for (ti, &ch) in t_chars.iter().enumerate() {
        if ch.to_ascii_lowercase() == q_chars[qi] {
            indices.push(ti);
            score += 10;
            if ti == 0 {
                score += 18;
            } else {
                let prev = t_chars[ti - 1];
                if prev == ' ' || prev == '-' || prev == '_' || prev == '/' || (prev.is_lowercase() && ch.is_uppercase()) {
                    score += if qi == 0 { 22 } else { 12 };
                }
            }
            if indices.len() >= 2 && indices[indices.len() - 1] == indices[indices.len() - 2] + 1 {
                consecutive += 1;
                score += 8 * consecutive;
            } else {
                consecutive = 0;
            }
            qi += 1;
            if qi == q_chars.len() {
                // Mild penalty for extra trailing characters so tighter matches rank first.
                score -= (t_chars.len() as i32 - q_chars.len() as i32).min(40);
                return Some((score, indices));
            }
        }
    }
    None
}

impl StatefulWidget for CommandPalette {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.open_spring.step(dt);
    }

    fn paint(&self, viewport: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let alpha = self.open_spring.value.clamp(0.0, 1.0);
        if !self.open && alpha <= 0.02 {
            return;
        }
        let width = (viewport.width * 0.46).clamp(420.0, 680.0);
        let results = self.results();
        let shown = results.len().min(self.max_visible_results);
        let row_h = 40.0;
        let height = 56.0 + shown as f32 * row_h + 16.0;
        let x = viewport.x + (viewport.width - width) * 0.5;
        let y = viewport.y + viewport.height * 0.16 - (1.0 - alpha) * 16.0;
        let modal = Rect::new(x, y, width, height);

        let mut glass = ctx.theme.glass;
        glass.tint_rgba[3] *= alpha;
        glass.specular_rim_rgba[3] *= alpha;
        batch.push_glass(modal, CornerRadii::uniform(18.0), glass, z);

        // Search bar field
        let input_rect = Rect::new(modal.x + 12.0, modal.y + 12.0, modal.width - 24.0, 38.0);
        batch.push_quad(
            input_rect,
            CornerRadii::uniform(10.0),
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.85 * alpha),
            1.0,
            z + 0.1,
        );

        for i in 0..shown {
            let ry = modal.y + 58.0 + i as f32 * row_h;
            let row = Rect::new(modal.x + 10.0, ry, modal.width - 20.0, row_h - 4.0);
            if i == self.selected_index {
                batch.push_quad(
                    row,
                    CornerRadii::uniform(10.0),
                    ColorRGBA::from_hex(&ctx.theme.primary_container, 0.78 * alpha),
                    0.0,
                    z + 0.15,
                );
            }
        }
    }
}
