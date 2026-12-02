//! Real interactive filesystem explorer (`furryties-files`) browsing `$HOME` and `/`
//! via `std::fs::read_dir`, supporting clickable & keyboard-navigable entries, parent `..`
//! navigation, human-readable file sizes, opening text files in `CODE`, and instant
//! wallpaper preview/activation.

use crate::apps::{clip_chars, point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{
    KEY_BACKSPACE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_HOME, KEY_KPENTER, KEY_PAGEDOWN, KEY_PAGEUP,
    KEY_UP,
};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::path::{Path, PathBuf};

/// Single directory listing item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
}

/// Interactive built-in file explorer.
pub struct FilesApp {
    pub current_dir: PathBuf,
    pub entries: Vec<FileEntry>,
    pub selected: usize,
    pub scroll: usize,
    pub show_hidden: bool,
    pub status: String,
}

impl FilesApp {
    pub fn new() -> Self {
        let start = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/"));
        Self::new_at(start)
    }

    pub fn new_at(dir: PathBuf) -> Self {
        let mut app = Self {
            current_dir: dir,
            entries: Vec::new(),
            selected: 0,
            scroll: 0,
            show_hidden: false,
            status: String::new(),
        };
        app.reload();
        app
    }

    /// Reads `self.current_dir` via `std::fs::read_dir` and sorts directories before files.
    pub fn reload(&mut self) {
        self.entries.clear();
        if let Some(parent) = self.current_dir.parent() {
            self.entries.push(FileEntry {
                name: "..".into(),
                path: parent.to_path_buf(),
                is_dir: true,
                size_bytes: 0,
            });
        }

        match std::fs::read_dir(&self.current_dir) {
            Ok(rd) => {
                let mut children = Vec::new();
                for entry in rd.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if !self.show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let path = entry.path();
                    let meta = entry.metadata().ok();
                    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or_else(|| path.is_dir());
                    let size_bytes = if is_dir {
                        0
                    } else {
                        meta.as_ref().map(|m| m.len()).unwrap_or(0)
                    };
                    children.push(FileEntry {
                        name,
                        path,
                        is_dir,
                        size_bytes,
                    });
                }
                children.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                });
                self.entries.extend(children);
                self.status = format!("{} items", self.entries.len());
            }
            Err(err) => {
                self.status = format!("Cannot read directory: {err}");
            }
        }

        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
        self.scroll = self.scroll.min(self.selected);
    }

    pub fn navigate_to(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            self.current_dir = dir;
            self.selected = 0;
            self.scroll = 0;
            self.reload();
        }
    }

    pub fn navigate_up(&mut self) {
        if let Some(parent) = self.current_dir.parent() {
            let p = parent.to_path_buf();
            self.navigate_to(p);
        }
    }

    /// Activates the currently selected entry: enters directories, applies wallpapers,
    /// or opens text/config files inside the Code Editor.
    pub fn activate_selected(&mut self) -> AppCommand {
        let Some(entry) = self.entries.get(self.selected).cloned() else {
            return AppCommand::None;
        };
        if entry.is_dir {
            self.navigate_to(entry.path);
            return AppCommand::None;
        }
        if furryties_theme::is_supported_wallpaper_ext(&entry.path)
            && !furryties_theme::is_poster_sidecar(&entry.path)
        {
            self.status = format!("Applied wallpaper {}", entry.name);
            return AppCommand::SetWallpaper(entry.path);
        }
        if entry.size_bytes <= 2 * 1024 * 1024 && !is_likely_binary_ext(&entry.path) {
            self.status = format!("Opening {} in Code Editor", entry.name);
            return AppCommand::OpenFileInEditor(entry.path);
        }
        self.status = format!("Binary/large file: {} ({})", entry.name, format_size(entry.size_bytes));
        AppCommand::Toast(self.status.clone())
    }

    fn toolbar_rects(rect: Rect) -> [(Rect, &'static str); 5] {
        let y = rect.y + 6.0;
        let h = 22.0;
        [
            (Rect::new(rect.x + 8.0, y, 52.0, h), "HOME"),
            (Rect::new(rect.x + 66.0, y, 36.0, h), "/"),
            (Rect::new(rect.x + 108.0, y, 44.0, h), "UP"),
            (Rect::new(rect.x + 158.0, y, 86.0, h), "WALLPAPERS"),
            (Rect::new(rect.x + 250.0, y, 66.0, h), "HIDDEN"),
        ]
    }
}

impl Default for FilesApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for FilesApp {
    fn app_id(&self) -> &str {
        "furryties-files"
    }

    fn title(&self) -> String {
        format!("Furryties Files - {}", clip_chars(&self.current_dir.display().to_string(), 34))
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        canvas.fill_rect_alpha(rect, [0.05, 0.06, 0.10, 0.92]);
        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];

        // Toolbar row
        let toolbar = Rect::new(rect.x, rect.y, rect.width, 34.0);
        canvas.fill_rect_alpha(toolbar, [0.09, 0.10, 0.16, 0.88]);
        for (btn_rect, label) in Self::toolbar_rects(rect) {
            if btn_rect.x + btn_rect.width > rect.x + rect.width - 8.0 {
                break;
            }
            let active = label == "HIDDEN" && self.show_hidden;
            let fill = if active {
                [accent_f[0], accent_f[1], accent_f[2], 0.65]
            } else {
                [1.0, 1.0, 1.0, 0.11]
            };
            canvas.blend_rounded_glass_rect(btn_rect, 6.0, fill, [1.0, 1.0, 1.0, 0.22]);
            canvas.draw_text_5x7_clipped(
                (btn_rect.x + 7.0) as i32,
                (btn_rect.y + 7.0) as i32,
                label,
                1,
                if active { [18, 20, 28] } else { [236, 240, 250] },
                btn_rect,
            );
        }

        // Current path bar
        let path_bar = Rect::new(rect.x + 8.0, rect.y + 38.0, (rect.width - 16.0).max(16.0), 20.0);
        canvas.fill_rect_alpha(path_bar, [0.08, 0.09, 0.14, 0.90]);
        let path_str = format!("PATH: {}", self.current_dir.display());
        let max_path_chars = ((path_bar.width - 12.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (path_bar.x + 6.0) as i32,
            (path_bar.y + 6.0) as i32,
            &clip_chars(&path_str, max_path_chars),
            1,
            theme.accent_rgb,
            path_bar,
        );

        // File entries list
        let list_top = rect.y + 64.0;
        let footer_h = 22.0;
        let row_h = 22.0f32;
        let list_h = (rect.height - 64.0 - footer_h - 4.0).max(row_h);
        let visible_rows = (list_h / row_h).floor().max(1.0) as usize;
        let start = self.scroll.min(self.entries.len());
        let end = (start + visible_rows).min(self.entries.len());

        for (offset, idx) in (start..end).enumerate() {
            let entry = &self.entries[idx];
            let ry = list_top + (offset as f32) * row_h;
            let row_rect = Rect::new(rect.x + 8.0, ry, (rect.width - 16.0).max(16.0), row_h - 2.0);
            let is_sel = idx == self.selected;

            if is_sel {
                canvas.blend_rounded_glass_rect(
                    row_rect,
                    5.0,
                    [accent_f[0], accent_f[1], accent_f[2], 0.32],
                    [accent_f[0], accent_f[1], accent_f[2], 0.72],
                );
            } else if offset % 2 == 1 {
                canvas.fill_rect_alpha(row_rect, [1.0, 1.0, 1.0, 0.03]);
            }

            let (badge, badge_rgb) = if entry.is_dir {
                ("[DIR]", theme.accent_rgb)
            } else if furryties_theme::is_video_wallpaper_ext(&entry.path) {
                ("[VID]", [168, 232, 218])
            } else if furryties_theme::is_image_wallpaper_ext(&entry.path) {
                ("[IMG]", [248, 214, 152])
            } else {
                ("[FIL]", [172, 184, 210])
            };

            canvas.draw_text_5x7_clipped(
                (row_rect.x + 6.0) as i32,
                (row_rect.y + 6.0) as i32,
                badge,
                1,
                badge_rgb,
                row_rect,
            );

            let size_label = if entry.is_dir {
                if entry.name == ".." {
                    "PARENT".to_string()
                } else {
                    "FOLDER".to_string()
                }
            } else {
                format_size(entry.size_bytes)
            };
            let size_w = (size_label.len() as f32) * 6.0 + 12.0;
            let name_max_chars = ((row_rect.width - 52.0 - size_w).max(12.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (row_rect.x + 44.0) as i32,
                (row_rect.y + 6.0) as i32,
                &clip_chars(&entry.name, name_max_chars),
                1,
                if is_sel { [252, 253, 255] } else { [226, 232, 246] },
                row_rect,
            );
            canvas.draw_text_5x7_clipped(
                (row_rect.x + row_rect.width - size_w + 4.0) as i32,
                (row_rect.y + 6.0) as i32,
                &size_label,
                1,
                [168, 178, 204],
                row_rect,
            );
        }

        // Status footer
        let footer = Rect::new(rect.x, rect.y + rect.height - footer_h, rect.width, footer_h);
        canvas.fill_rect_alpha(footer, [0.09, 0.10, 0.16, 0.90]);
        let msg = format!(
            "{}  |  CLICK/ENTER OPEN  BACKSPACE UP  H HIDDEN  R REFRESH",
            self.status
        );
        let max_f = ((footer.width - 16.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (footer.x + 8.0) as i32,
            (footer.y + 7.0) as i32,
            &clip_chars(&msg, max_f),
            1,
            [176, 188, 214],
            footer,
        );
    }

    fn handle_key(&mut self, key: u16, _mods: Modifiers, ch: Option<char>) -> AppCommand {
        match key {
            KEY_UP => {
                if self.selected > 0 {
                    self.selected -= 1;
                    if self.selected < self.scroll {
                        self.scroll = self.selected;
                    }
                }
                AppCommand::None
            }
            KEY_DOWN => {
                if self.selected + 1 < self.entries.len() {
                    self.selected += 1;
                    if self.selected >= self.scroll + 16 {
                        self.scroll = self.selected.saturating_sub(15);
                    }
                }
                AppCommand::None
            }
            KEY_PAGEUP => {
                self.selected = self.selected.saturating_sub(10);
                self.scroll = self.scroll.min(self.selected);
                AppCommand::None
            }
            KEY_PAGEDOWN => {
                if !self.entries.is_empty() {
                    self.selected = (self.selected + 10).min(self.entries.len() - 1);
                    if self.selected >= self.scroll + 16 {
                        self.scroll = self.selected.saturating_sub(15);
                    }
                }
                AppCommand::None
            }
            KEY_HOME => {
                self.selected = 0;
                self.scroll = 0;
                AppCommand::None
            }
            KEY_END => {
                if !self.entries.is_empty() {
                    self.selected = self.entries.len() - 1;
                    self.scroll = self.selected.saturating_sub(15);
                }
                AppCommand::None
            }
            KEY_ENTER | KEY_KPENTER => self.activate_selected(),
            KEY_BACKSPACE => {
                self.navigate_up();
                AppCommand::None
            }
            _ => match ch {
                Some('h' | 'H') => {
                    self.show_hidden = !self.show_hidden;
                    self.reload();
                    AppCommand::None
                }
                Some('r' | 'R') => {
                    self.reload();
                    AppCommand::None
                }
                _ => AppCommand::None,
            },
        }
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        for (btn_rect, label) in Self::toolbar_rects(rect) {
            if point_in_rect(btn_rect, x, y) {
                match label {
                    "HOME" => {
                        let home = std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_else(|| PathBuf::from("/"));
                        self.navigate_to(home);
                    }
                    "/" => self.navigate_to(PathBuf::from("/")),
                    "UP" => self.navigate_up(),
                    "WALLPAPERS" => {
                        let sys_wp = PathBuf::from(furryties_theme::DEFAULT_WALLPAPER_DIR);
                        if sys_wp.is_dir() {
                            self.navigate_to(sys_wp);
                        } else if Path::new("assets/wallpapers").is_dir() {
                            self.navigate_to(PathBuf::from("assets/wallpapers"));
                        }
                    }
                    "HIDDEN" => {
                        self.show_hidden = !self.show_hidden;
                        self.reload();
                    }
                    _ => {}
                }
                return AppCommand::None;
            }
        }

        let list_top = rect.y + 64.0;
        let row_h = 22.0f32;
        if y >= list_top && y < rect.y + rect.height - 22.0 {
            let offset = ((y - list_top) / row_h).floor() as usize;
            let idx = self.scroll + offset;
            if idx < self.entries.len() {
                self.selected = idx;
                return self.activate_selected();
            }
        }

        AppCommand::None
    }

    fn open_path(&mut self, path: &Path) -> bool {
        if path.is_dir() {
            self.navigate_to(path.to_path_buf());
            true
        } else {
            false
        }
    }
}

fn is_likely_binary_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "so" | "o" | "a" | "bin" | "iso" | "img" | "gz" | "xz" | "zst" | "zip" | "tar"
                    | "pdf" | "elf" | "exe" | "dll" | "wasm"
            )
        })
        .unwrap_or(false)
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}
