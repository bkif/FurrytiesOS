//! Real interactive Power Menu (`furryties-power` / `Super+Escape`) providing
//! clickable and keyboard-accessible **Reboot** (`systemctl reboot`), **Shutdown**
//! (`systemctl poweroff`), **Switch to TTY2** (`chvt 2`), and **Cancel** actions.

use crate::apps::{point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{KEY_ENTER, KEY_ESC, KEY_KPENTER, KEY_LEFT, KEY_RIGHT};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerChoice {
    Reboot,
    Shutdown,
    SwitchTty2,
    Cancel,
}

const POWER_CHOICES: [(PowerChoice, &str, &str, [f32; 4]); 4] = [
    (PowerChoice::Reboot, "REBOOT", "[R]", [0.85, 0.54, 0.22, 0.72]),
    (PowerChoice::Shutdown, "SHUTDOWN", "[S]", [0.86, 0.26, 0.34, 0.78]),
    (PowerChoice::SwitchTty2, "TTY2", "[2]", [0.34, 0.56, 0.86, 0.70]),
    (PowerChoice::Cancel, "CANCEL", "[ESC]", [1.0, 1.0, 1.0, 0.16]),
];

/// Interactive power control panel.
pub struct PowerMenuApp {
    pub selected: usize,
}

impl PowerMenuApp {
    pub fn new() -> Self {
        Self { selected: 3 } // Safe default highlight on Cancel
    }

    pub fn reset(&mut self) {
        self.selected = 3;
    }

    pub fn button_rect(rect: Rect, idx: usize) -> Rect {
        let pad = 16.0;
        let gap = 8.0;
        let count = POWER_CHOICES.len() as f32;
        let btn_w = ((rect.width - pad * 2.0 - gap * (count - 1.0)) / count).max(60.0);
        let btn_h = 46.0;
        let y = rect.y + (rect.height - btn_h - 24.0).max(74.0);
        Rect::new(rect.x + pad + (idx as f32) * (btn_w + gap), y, btn_w, btn_h)
    }

    fn command_for(choice: PowerChoice) -> AppCommand {
        match choice {
            PowerChoice::Reboot => AppCommand::PowerReboot,
            PowerChoice::Shutdown => AppCommand::PowerShutdown,
            PowerChoice::SwitchTty2 => AppCommand::PowerSwitchTty2,
            PowerChoice::Cancel => AppCommand::CloseSelf,
        }
    }
}

impl Default for PowerMenuApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for PowerMenuApp {
    fn app_id(&self) -> &str {
        "furryties-power"
    }

    fn title(&self) -> String {
        "Furryties Power Menu".into()
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        canvas.blend_rounded_glass_rect(
            rect,
            18.0,
            [0.06, 0.07, 0.12, 0.94],
            [0.95, 0.42, 0.48, 0.80],
        );

        canvas.draw_text_5x7_clipped(
            (rect.x + 20.0) as i32,
            (rect.y + 18.0) as i32,
            "SESSION POWER MENU",
            2,
            [248, 244, 250],
            rect,
        );
        canvas.draw_text_5x7_clipped(
            (rect.x + 20.0) as i32,
            (rect.y + 46.0) as i32,
            "CLICK AN ACTION OR PRESS [R] REBOOT  [S] SHUTDOWN  [2] TTY2  [ESC] CANCEL",
            1,
            [188, 194, 218],
            rect,
        );

        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];

        for (idx, (_, label, hint, color)) in POWER_CHOICES.iter().enumerate() {
            let br = Self::button_rect(rect, idx);
            let is_sel = idx == self.selected;
            let rim = if is_sel {
                [accent_f[0], accent_f[1], accent_f[2], 0.95]
            } else {
                [1.0, 1.0, 1.0, 0.28]
            };
            canvas.blend_rounded_glass_rect(br, 10.0, *color, rim);
            let lw = (label.len() as f32) * 6.0;
            canvas.draw_text_5x7_clipped(
                (br.x + (br.width - lw) * 0.5) as i32,
                (br.y + 12.0) as i32,
                label,
                1,
                [248, 250, 255],
                br,
            );
            let hw = (hint.len() as f32) * 6.0;
            canvas.draw_text_5x7_clipped(
                (br.x + (br.width - hw) * 0.5) as i32,
                (br.y + 27.0) as i32,
                hint,
                1,
                [220, 224, 238],
                br,
            );
        }
    }

    fn handle_key(&mut self, key: u16, _mods: Modifiers, ch: Option<char>) -> AppCommand {
        match key {
            KEY_ESC => AppCommand::CloseSelf,
            KEY_LEFT => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                AppCommand::None
            }
            KEY_RIGHT => {
                if self.selected + 1 < POWER_CHOICES.len() {
                    self.selected += 1;
                }
                AppCommand::None
            }
            KEY_ENTER | KEY_KPENTER => Self::command_for(POWER_CHOICES[self.selected].0),
            _ => match ch {
                Some('r' | 'R') => AppCommand::PowerReboot,
                Some('s' | 'S') => AppCommand::PowerShutdown,
                Some('2') => AppCommand::PowerSwitchTty2,
                Some('l' | 'L') => AppCommand::PowerLockSession,
                _ => AppCommand::None,
            },
        }
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        for (idx, (choice, _, _, _)) in POWER_CHOICES.iter().enumerate() {
            if point_in_rect(Self::button_rect(rect, idx), x, y) {
                self.selected = idx;
                return Self::command_for(*choice);
            }
        }
        AppCommand::None
    }
}
