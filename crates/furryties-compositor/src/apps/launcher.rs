//! Real searchable interactive App & Command Launcher (`furryties-launcher` / `Super+Space`).
//! Typing filters built-in FurrytiesOS applications in real time or offers running any
//! typed shell command inside `furryties-term`.

use crate::apps::{clip_chars, point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{KEY_BACKSPACE, KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KPENTER, KEY_UP};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;

#[derive(Debug, Clone)]
pub struct LauncherItem {
    pub name: String,
    pub subtitle: String,
    pub app_id: Option<String>,
    pub command: Option<String>,
}

const BUILTIN_APPS: [(&str, &str, &str); 9] = [
    ("Terminal", "Interactive Bash PTY Shell  [Super+Enter]", "furryties-term"),
    ("Firefox", "Wayland Web Browser  [Super+B]", "firefox"),
    ("Steam", "PC Gaming & Proton Launcher  [Super+G]", "steam"),
    ("Files", "Filesystem Explorer & Wallpaper Picker  [Super+E]", "furryties-files"),
    ("System Monitor", "Live /proc CPU, RAM & Processes  [Super+M]", "furryties-monitor"),
    ("Code Editor", "Interactive Multi-Line Text Editor  [Super+D]", "furryties-code"),
    ("Settings", "Wallpapers, Matugen Presets & Network  [Super+S]", "furryties-settings"),
    ("AI Studio", "Ollama / Local AI Terminal  [Super+A]", "furryties-ai"),
    ("Power Menu", "Reboot, Shutdown & Switch TTY2  [Super+Esc]", "furryties-power"),
];

/// Interactive searchable app & shell command launcher.
pub struct LauncherApp {
    pub query: String,
    pub selected: usize,
}

impl LauncherApp {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            selected: 0,
        }
    }

    pub fn reset(&mut self) {
        self.query.clear();
        self.selected = 0;
    }

    pub fn filtered_items(&self) -> Vec<LauncherItem> {
        let q = self.query.trim().to_ascii_lowercase();
        let mut items: Vec<LauncherItem> = BUILTIN_APPS
            .iter()
            .filter(|(name, sub, id)| {
                q.is_empty()
                    || name.to_ascii_lowercase().contains(&q)
                    || sub.to_ascii_lowercase().contains(&q)
                    || id.to_ascii_lowercase().contains(&q)
            })
            .map(|(name, sub, id)| LauncherItem {
                name: (*name).to_string(),
                subtitle: (*sub).to_string(),
                app_id: Some((*id).to_string()),
                command: None,
            })
            .collect();

        let trimmed = self.query.trim();
        if !trimmed.is_empty() {
            items.push(LauncherItem {
                name: format!("Run in Terminal: {trimmed}"),
                subtitle: "Execute shell command inside furryties-term".into(),
                app_id: None,
                command: Some(trimmed.to_string()),
            });
        }
        items
    }

    fn activate_item(&mut self, item: &LauncherItem) -> AppCommand {
        self.reset();
        if let Some(ref app_id) = item.app_id {
            AppCommand::LaunchApp(app_id.clone())
        } else if let Some(ref cmd) = item.command {
            AppCommand::RunInTerminal(cmd.clone())
        } else {
            AppCommand::CloseSelf
        }
    }

    fn row_rect(rect: Rect, idx: usize) -> Rect {
        let row_h = 34.0f32;
        Rect::new(
            rect.x + 14.0,
            rect.y + 72.0 + (idx as f32) * (row_h + 4.0),
            (rect.width - 28.0).max(40.0),
            row_h,
        )
    }
}

impl Default for LauncherApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for LauncherApp {
    fn app_id(&self) -> &str {
        "furryties-launcher"
    }

    fn title(&self) -> String {
        "Furryties Launcher".into()
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];
        canvas.blend_rounded_glass_rect(
            rect,
            16.0,
            [0.06, 0.07, 0.12, 0.92],
            [accent_f[0], accent_f[1], accent_f[2], 0.78],
        );

        canvas.draw_text_5x7_clipped(
            (rect.x + 16.0) as i32,
            (rect.y + 14.0) as i32,
            "FURRYTIES LAUNCHER",
            2,
            [246, 248, 255],
            rect,
        );

        // Search input box
        let search_r = Rect::new(rect.x + 14.0, rect.y + 38.0, (rect.width - 28.0).max(40.0), 26.0);
        canvas.blend_rounded_glass_rect(
            search_r,
            8.0,
            [0.10, 0.12, 0.19, 0.92],
            [accent_f[0], accent_f[1], accent_f[2], 0.72],
        );
        let search_text = if self.query.is_empty() {
            "Type to filter apps or run a bash command...".to_string()
        } else {
            format!("> {}_", self.query)
        };
        let max_q = ((search_r.width - 16.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (search_r.x + 10.0) as i32,
            (search_r.y + 9.0) as i32,
            &clip_chars(&search_text, max_q),
            1,
            if self.query.is_empty() {
                [146, 158, 186]
            } else {
                [248, 250, 255]
            },
            search_r,
        );

        let items = self.filtered_items();
        let max_rows = (((rect.height - 96.0).max(38.0)) / 38.0).floor().max(1.0) as usize;
        let clamped_sel = self.selected.min(items.len().saturating_sub(1));

        for (idx, item) in items.iter().take(max_rows).enumerate() {
            let rr = Self::row_rect(rect, idx);
            let is_sel = idx == clamped_sel;
            let fill = if is_sel {
                [accent_f[0], accent_f[1], accent_f[2], 0.34]
            } else {
                [1.0, 1.0, 1.0, 0.06]
            };
            let rim = if is_sel {
                [accent_f[0], accent_f[1], accent_f[2], 0.80]
            } else {
                [1.0, 1.0, 1.0, 0.14]
            };
            canvas.blend_rounded_glass_rect(rr, 8.0, fill, rim);
            let max_c = ((rr.width - 20.0).max(8.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (rr.x + 10.0) as i32,
                (rr.y + 6.0) as i32,
                &clip_chars(&item.name, max_c),
                1,
                [246, 248, 255],
                rr,
            );
            canvas.draw_text_5x7_clipped(
                (rr.x + 10.0) as i32,
                (rr.y + 19.0) as i32,
                &clip_chars(&item.subtitle, max_c),
                1,
                if is_sel { theme.accent_rgb } else { [164, 176, 206] },
                rr,
            );
        }
    }

    fn handle_key(&mut self, key: u16, mods: Modifiers, ch: Option<char>) -> AppCommand {
        let items = self.filtered_items();
        match key {
            KEY_ESC => {
                self.reset();
                AppCommand::CloseSelf
            }
            KEY_UP => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                AppCommand::None
            }
            KEY_DOWN => {
                if self.selected + 1 < items.len() {
                    self.selected += 1;
                }
                AppCommand::None
            }
            KEY_BACKSPACE => {
                self.query.pop();
                self.selected = 0;
                AppCommand::None
            }
            KEY_ENTER | KEY_KPENTER => {
                let idx = self.selected.min(items.len().saturating_sub(1));
                if let Some(item) = items.get(idx) {
                    self.activate_item(item)
                } else {
                    AppCommand::CloseSelf
                }
            }
            _ => {
                if !mods.ctrl && !mods.alt {
                    if let Some(c) = ch {
                        if !c.is_control() {
                            self.query.push(c);
                            self.selected = 0;
                        }
                    }
                }
                AppCommand::None
            }
        }
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        let items = self.filtered_items();
        let max_rows = (((rect.height - 96.0).max(38.0)) / 38.0).floor().max(1.0) as usize;
        for (idx, item) in items.iter().take(max_rows).enumerate() {
            if point_in_rect(Self::row_rect(rect, idx), x, y) {
                return self.activate_item(item);
            }
        }
        AppCommand::None
    }
}
