//! Real interactive multi-line text & code editor (`furryties-code`) supporting
//! typing, newlines, backspace/delete, cursor navigation, mouse cursor placement,
//! opening files from `FILE`, and saving to disk with `Ctrl+S` or the `[SAVE]` button.

use crate::apps::{clip_chars, point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{
    KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_HOME, KEY_KPENTER, KEY_LEFT,
    KEY_PAGEDOWN, KEY_PAGEUP, KEY_RIGHT, KEY_TAB, KEY_UP,
};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::path::{Path, PathBuf};

/// Interactive multi-line text/code editor surface.
pub struct EditorApp {
    pub file_path: Option<PathBuf>,
    pub lines: Vec<String>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub scroll_row: usize,
    pub dirty: bool,
    pub status_msg: String,
}

impl EditorApp {
    pub fn new() -> Self {
        Self {
            file_path: None,
            lines: vec![
                "# Furryties Code Editor".into(),
                "# Type here, open files from FILE, or press Ctrl+S to save.".into(),
                String::new(),
            ],
            cursor_row: 2,
            cursor_col: 0,
            scroll_row: 0,
            dirty: false,
            status_msg: "READY".into(),
        }
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let mut parsed: Vec<String> = raw.lines().map(String::from).collect();
        if parsed.is_empty() {
            parsed.push(String::new());
        }
        self.lines = parsed;
        self.file_path = Some(path.to_path_buf());
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_row = 0;
        self.dirty = false;
        self.status_msg = format!("OPENED {}", path.display());
        Ok(())
    }

    pub fn save(&mut self) -> Result<PathBuf, String> {
        let target = self.file_path.clone().unwrap_or_else(|| {
            let base = std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .unwrap_or_else(std::env::temp_dir);
            base.join("furryties-note.txt")
        });
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut content = self.lines.join("\n");
        content.push('\n');
        std::fs::write(&target, content)
            .map_err(|e| format!("Save failed ({}): {e}", target.display()))?;
        self.file_path = Some(target.clone());
        self.dirty = false;
        self.status_msg = format!("SAVED {}", target.display());
        Ok(target)
    }

    fn save_button_rect(rect: Rect) -> Rect {
        Rect::new(rect.x + rect.width - 74.0, rect.y + 5.0, 64.0, 20.0)
    }

    fn ensure_cursor_visible(&mut self, visible_rows: usize) {
        let rows = visible_rows.max(1);
        if self.cursor_row < self.scroll_row {
            self.scroll_row = self.cursor_row;
        } else if self.cursor_row >= self.scroll_row + rows {
            self.scroll_row = self.cursor_row + 1 - rows;
        }
    }

    fn char_to_byte_idx(line: &str, char_idx: usize) -> usize {
        line.char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(line.len())
    }

    fn line_char_len(&self, row: usize) -> usize {
        self.lines
            .get(row)
            .map(|l| l.chars().count())
            .unwrap_or(0)
    }

    fn insert_char(&mut self, ch: char) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        let row = self.cursor_row.min(self.lines.len() - 1);
        let line = &mut self.lines[row];
        let col = self.cursor_col.min(line.chars().count());
        let byte_idx = Self::char_to_byte_idx(line, col);
        line.insert(byte_idx, ch);
        self.cursor_col = col + 1;
        self.dirty = true;
    }

    fn insert_newline(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        let row = self.cursor_row.min(self.lines.len() - 1);
        let col = self.cursor_col.min(self.line_char_len(row));
        let byte_idx = Self::char_to_byte_idx(&self.lines[row], col);
        let tail = self.lines[row].split_off(byte_idx);
        self.lines.insert(row + 1, tail);
        self.cursor_row = row + 1;
        self.cursor_col = 0;
        self.dirty = true;
        self.ensure_cursor_visible(20);
    }

    fn backspace(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        let row = self.cursor_row.min(self.lines.len() - 1);
        if self.cursor_col > 0 {
            let col = self.cursor_col.min(self.line_char_len(row));
            if col > 0 {
                let start_b = Self::char_to_byte_idx(&self.lines[row], col - 1);
                let end_b = Self::char_to_byte_idx(&self.lines[row], col);
                self.lines[row].replace_range(start_b..end_b, "");
                self.cursor_col = col - 1;
                self.dirty = true;
            }
        } else if row > 0 {
            let current = self.lines.remove(row);
            let prev_len = self.line_char_len(row - 1);
            self.lines[row - 1].push_str(&current);
            self.cursor_row = row - 1;
            self.cursor_col = prev_len;
            self.dirty = true;
            self.ensure_cursor_visible(20);
        }
    }

    fn delete_char(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        let row = self.cursor_row.min(self.lines.len() - 1);
        let len = self.line_char_len(row);
        if self.cursor_col < len {
            let start_b = Self::char_to_byte_idx(&self.lines[row], self.cursor_col);
            let end_b = Self::char_to_byte_idx(&self.lines[row], self.cursor_col + 1);
            self.lines[row].replace_range(start_b..end_b, "");
            self.dirty = true;
        } else if row + 1 < self.lines.len() {
            let next = self.lines.remove(row + 1);
            self.lines[row].push_str(&next);
            self.dirty = true;
        }
    }
}

impl Default for EditorApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for EditorApp {
    fn app_id(&self) -> &str {
        "furryties-code"
    }

    fn title(&self) -> String {
        let name = self
            .file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("untitled.txt");
        let star = if self.dirty { "*" } else { "" };
        format!("Furryties Code - {name}{star}")
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        canvas.fill_rect_alpha(rect, [0.05, 0.06, 0.09, 0.94]);
        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];

        // Top editor toolbar
        let toolbar = Rect::new(rect.x, rect.y, rect.width, 30.0);
        canvas.fill_rect_alpha(toolbar, [0.09, 0.10, 0.16, 0.90]);
        let path_label = self
            .file_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "untitled.txt (Ctrl+S saves to ~/furryties-note.txt)".into());
        let max_p = ((rect.width - 96.0).max(12.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (rect.x + 10.0) as i32,
            (rect.y + 11.0) as i32,
            &clip_chars(&path_label, max_p),
            1,
            [224, 230, 246],
            toolbar,
        );
        let save_btn = Self::save_button_rect(rect);
        canvas.blend_rounded_glass_rect(
            save_btn,
            6.0,
            [accent_f[0], accent_f[1], accent_f[2], if self.dirty { 0.72 } else { 0.32 }],
            [1.0, 1.0, 1.0, 0.28],
        );
        canvas.draw_text_5x7_clipped(
            (save_btn.x + 18.0) as i32,
            (save_btn.y + 6.0) as i32,
            "SAVE",
            1,
            [248, 250, 255],
            save_btn,
        );

        // Text editing area with line number gutter
        let body_top = rect.y + 34.0;
        let footer_h = 20.0;
        let body_h = (rect.height - 34.0 - footer_h - 4.0).max(16.0);
        let gutter_w = 38.0f32;
        let cell_h = 12i32;
        let cell_w = 6i32;
        let visible_rows = ((body_h as i32) / cell_h).max(1) as usize;

        let gutter_rect = Rect::new(rect.x, body_top, gutter_w, body_h);
        canvas.fill_rect_alpha(gutter_rect, [0.07, 0.08, 0.13, 0.86]);

        let text_area = Rect::new(
            rect.x + gutter_w + 6.0,
            body_top,
            (rect.width - gutter_w - 12.0).max(16.0),
            body_h,
        );
        let max_cols = ((text_area.width as i32) / cell_w).max(1) as usize;

        let start = self.scroll_row.min(self.lines.len());
        let end = (start + visible_rows).min(self.lines.len());
        for (vis_idx, row_idx) in (start..end).enumerate() {
            let py = body_top as i32 + (vis_idx as i32) * cell_h;
            if row_idx == self.cursor_row {
                canvas.fill_rect_alpha(
                    Rect::new(rect.x + gutter_w, py as f32 - 1.0, rect.width - gutter_w, cell_h as f32),
                    [accent_f[0], accent_f[1], accent_f[2], 0.14],
                );
            }
            let num_str = format!("{:>4}", row_idx + 1);
            canvas.draw_text_5x7_clipped(
                (rect.x + 6.0) as i32,
                py + 2,
                &num_str,
                1,
                if row_idx == self.cursor_row {
                    theme.accent_rgb
                } else {
                    [116, 126, 154]
                },
                gutter_rect,
            );

            let line = &self.lines[row_idx];
            let shown: String = line.chars().take(max_cols).collect();
            let line_rgb = if line.trim_start().starts_with('#') || line.trim_start().starts_with("//") {
                [142, 162, 194]
            } else {
                [234, 238, 248]
            };
            canvas.draw_text_5x7_clipped(
                text_area.x as i32,
                py + 2,
                &shown,
                1,
                line_rgb,
                text_area,
            );

            if row_idx == self.cursor_row && self.cursor_col <= max_cols {
                let cx = text_area.x + (self.cursor_col as f32) * (cell_w as f32);
                canvas.fill_rect_alpha(
                    Rect::new(cx, py as f32, 2.0, 10.0),
                    [accent_f[0], accent_f[1], accent_f[2], 0.96],
                );
            }
        }

        // Bottom status strip
        let footer = Rect::new(rect.x, rect.y + rect.height - footer_h, rect.width, footer_h);
        canvas.fill_rect_alpha(footer, [0.09, 0.10, 0.16, 0.90]);
        let state_str = if self.dirty { "MODIFIED" } else { "SAVED" };
        let status = format!(
            "LN {} COL {}  |  {}  |  {}  |  CTRL+S SAVE",
            self.cursor_row + 1,
            self.cursor_col + 1,
            state_str,
            self.status_msg
        );
        let max_s = ((footer.width - 16.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (footer.x + 8.0) as i32,
            (footer.y + 6.0) as i32,
            &clip_chars(&status, max_s),
            1,
            [176, 188, 214],
            footer,
        );
    }

    fn handle_key(&mut self, key: u16, mods: Modifiers, ch: Option<char>) -> AppCommand {
        if mods.ctrl && matches!(ch, Some('s' | 'S')) {
            return match self.save() {
                Ok(p) => AppCommand::Toast(format!("SAVED {}", p.display())),
                Err(e) => {
                    self.status_msg = e.clone();
                    AppCommand::Toast(e)
                }
            };
        }

        match key {
            KEY_ENTER | KEY_KPENTER => self.insert_newline(),
            KEY_BACKSPACE => self.backspace(),
            KEY_DELETE => self.delete_char(),
            KEY_TAB => {
                for _ in 0..4 {
                    self.insert_char(' ');
                }
            }
            KEY_UP => {
                if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_row));
                    self.ensure_cursor_visible(20);
                }
            }
            KEY_DOWN => {
                if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_row));
                    self.ensure_cursor_visible(20);
                }
            }
            KEY_LEFT => {
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    self.cursor_col = self.line_char_len(self.cursor_row);
                    self.ensure_cursor_visible(20);
                }
            }
            KEY_RIGHT => {
                let len = self.line_char_len(self.cursor_row);
                if self.cursor_col < len {
                    self.cursor_col += 1;
                } else if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    self.cursor_col = 0;
                    self.ensure_cursor_visible(20);
                }
            }
            KEY_HOME => self.cursor_col = 0,
            KEY_END => self.cursor_col = self.line_char_len(self.cursor_row),
            KEY_PAGEUP => {
                self.cursor_row = self.cursor_row.saturating_sub(12);
                self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_row));
                self.ensure_cursor_visible(20);
            }
            KEY_PAGEDOWN => {
                if !self.lines.is_empty() {
                    self.cursor_row = (self.cursor_row + 12).min(self.lines.len() - 1);
                    self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_row));
                    self.ensure_cursor_visible(20);
                }
            }
            _ => {
                if !mods.ctrl && !mods.alt {
                    if let Some(c) = ch {
                        if !c.is_control() {
                            self.insert_char(c);
                        }
                    }
                }
            }
        }
        AppCommand::None
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        if point_in_rect(Self::save_button_rect(rect), x, y) {
            return match self.save() {
                Ok(p) => AppCommand::Toast(format!("SAVED {}", p.display())),
                Err(e) => {
                    self.status_msg = e.clone();
                    AppCommand::Toast(e)
                }
            };
        }

        let body_top = rect.y + 34.0;
        let text_x = rect.x + 44.0;
        if y >= body_top && y < rect.y + rect.height - 20.0 && !self.lines.is_empty() {
            let row_off = ((y - body_top) / 12.0).floor().max(0.0) as usize;
            let row = (self.scroll_row + row_off).min(self.lines.len() - 1);
            let col_off = ((x - text_x) / 6.0).round().max(0.0) as usize;
            self.cursor_row = row;
            self.cursor_col = col_off.min(self.line_char_len(row));
        }
        AppCommand::None
    }

    fn open_path(&mut self, path: &Path) -> bool {
        match self.load_file(path) {
            Ok(()) => true,
            Err(e) => {
                self.status_msg = e;
                false
            }
        }
    }
}
