//! Real interactive Settings & Wallpaper Switcher (`furryties-settings`) listing
//! wallpapers in `/usr/share/backgrounds/furryties/` (with repo fallback), offering
//! clickable instant wallpaper switching, Matugen HCT pastel/dark theme presets,
//! and live Linux network/system status.

use crate::apps::{clip_chars, point_in_rect, AppCommand, AppTheme, InteractiveApp};
use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::evdev::{KEY_DOWN, KEY_ENTER, KEY_KPENTER, KEY_UP};
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct ThemePreset {
    pub name: &'static str,
    pub seed_hex: &'static str,
    pub dark_mode: bool,
    pub swatch_rgb: [u8; 3],
}

pub const THEME_PRESETS: [ThemePreset; 6] = [
    ThemePreset {
        name: "LULU PASTEL",
        seed_hex: "#E8A2B8",
        dark_mode: true,
        swatch_rgb: [232, 162, 184],
    },
    ThemePreset {
        name: "LAVENDER",
        seed_hex: "#D0BCFF",
        dark_mode: true,
        swatch_rgb: [208, 188, 255],
    },
    ThemePreset {
        name: "ARCTIC CYAN",
        seed_hex: "#6CE5E8",
        dark_mode: true,
        swatch_rgb: [108, 229, 232],
    },
    ThemePreset {
        name: "EMERALD MINT",
        seed_hex: "#7CE0B0",
        dark_mode: true,
        swatch_rgb: [124, 224, 176],
    },
    ThemePreset {
        name: "SUNSET PEACH",
        seed_hex: "#F4A582",
        dark_mode: true,
        swatch_rgb: [244, 165, 130],
    },
    ThemePreset {
        name: "DAYLIGHT",
        seed_hex: "#E8A2B8",
        dark_mode: false,
        swatch_rgb: [248, 224, 236],
    },
];

/// Interactive settings & wallpaper gallery application.
pub struct SettingsApp {
    pub wallpapers: Vec<PathBuf>,
    pub selected_wp: usize,
    pub hostname: String,
    pub net_interfaces: Vec<(String, String)>,
    pub status_msg: String,
    last_net_refresh: Instant,
}

impl SettingsApp {
    pub fn new() -> Self {
        let mut app = Self {
            wallpapers: Vec::new(),
            selected_wp: 0,
            hostname: read_hostname(),
            net_interfaces: Vec::new(),
            status_msg: "Click any wallpaper or Matugen preset to apply instantly".into(),
            last_net_refresh: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
        };
        app.scan_wallpapers();
        app.refresh_network();
        app
    }

    pub fn scan_wallpapers(&mut self) {
        let mut found = Vec::new();
        for dir in [
            Path::new(furryties_theme::DEFAULT_WALLPAPER_DIR),
            Path::new("assets/wallpapers"),
            Path::new("archiso-profile/airootfs/usr/share/backgrounds/furryties"),
        ] {
            if dir.is_dir() {
                found = furryties_theme::discover_wallpapers(dir);
                if !found.is_empty() {
                    break;
                }
            }
        }
        // Always prioritize furryties-03.mp4 first if present
        found.sort_by(|a, b| {
            let a_lulu = a
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("furryties-03.mp4"))
                .unwrap_or(false);
            let b_lulu = b
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("furryties-03.mp4"))
                .unwrap_or(false);
            b_lulu.cmp(&a_lulu).then_with(|| a.cmp(b))
        });

        // If running in a bare environment without bundled files, still expose canonical entries
        if found.is_empty() {
            found = vec![
                PathBuf::from(furryties_theme::LULU_PASTEL_WALLPAPER_PATH),
                PathBuf::from(furryties_theme::LEGACY_DEFAULT_WALLPAPER_PATH),
                PathBuf::from("/usr/share/backgrounds/furryties/furryties-01.jpg"),
                PathBuf::from("/usr/share/backgrounds/furryties/furryties-02.jpg"),
            ];
        }

        self.wallpapers = found;
        if self.selected_wp >= self.wallpapers.len() {
            self.selected_wp = 0;
        }
    }

    pub fn refresh_network(&mut self) {
        self.last_net_refresh = Instant::now();
        self.hostname = read_hostname();
        let mut ifaces = Vec::new();
        if let Ok(rd) = std::fs::read_dir("/sys/class/net") {
            let mut names: Vec<String> = rd
                .flatten()
                .filter_map(|e| e.file_name().to_str().map(String::from))
                .filter(|n| n != "lo")
                .collect();
            names.sort();
            for name in names {
                let state = std::fs::read_to_string(format!("/sys/class/net/{name}/operstate"))
                    .unwrap_or_else(|_| "unknown".into())
                    .trim()
                    .to_ascii_uppercase();
                ifaces.push((name, state));
            }
        }
        if ifaces.is_empty() {
            ifaces.push(("eth0".into(), "UNKNOWN".into()));
        }
        self.net_interfaces = ifaces;
    }

    fn preset_rect(rect: Rect, idx: usize) -> Rect {
        let col = idx % 3;
        let row = idx / 3;
        let pad_x = 12.0;
        let gap = 8.0;
        let avail_w = (rect.width - pad_x * 2.0 - gap * 2.0).max(90.0);
        let btn_w = avail_w / 3.0;
        let btn_h = 28.0;
        let top = rect.y + 198.0;
        Rect::new(
            rect.x + pad_x + (col as f32) * (btn_w + gap),
            top + (row as f32) * (btn_h + 6.0),
            btn_w,
            btn_h,
        )
    }

    fn wallpaper_row_rect(rect: Rect, idx: usize) -> Rect {
        let row_h = 24.0;
        Rect::new(
            rect.x + 12.0,
            rect.y + 34.0 + (idx as f32) * row_h,
            (rect.width - 24.0).max(60.0),
            row_h - 3.0,
        )
    }
}

impl Default for SettingsApp {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApp for SettingsApp {
    fn app_id(&self) -> &str {
        "furryties-settings"
    }

    fn title(&self) -> String {
        "Furryties Settings".into()
    }

    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        canvas.fill_rect_alpha(rect, [0.05, 0.06, 0.10, 0.93]);
        let accent_f = [
            theme.accent_rgb[0] as f32 / 255.0,
            theme.accent_rgb[1] as f32 / 255.0,
            theme.accent_rgb[2] as f32 / 255.0,
        ];

        // Section 1: Wallpapers
        canvas.draw_text_5x7_clipped(
            (rect.x + 12.0) as i32,
            (rect.y + 12.0) as i32,
            "LIVE & STATIC WALLPAPERS  (CLICK OR ENTER TO SWITCH)",
            1,
            theme.accent_rgb,
            rect,
        );

        let max_wp = 6usize.min(self.wallpapers.len());
        for (idx, path) in self.wallpapers.iter().take(max_wp).enumerate() {
            let rr = Self::wallpaper_row_rect(rect, idx);
            let is_active = theme.active_wallpaper == path.display().to_string()
                || path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| theme.active_wallpaper.ends_with(n))
                    .unwrap_or(false);
            let is_sel = idx == self.selected_wp;

            let bg = if is_active {
                [accent_f[0], accent_f[1], accent_f[2], 0.36]
            } else if is_sel {
                [1.0, 1.0, 1.0, 0.14]
            } else {
                [1.0, 1.0, 1.0, 0.06]
            };
            let rim = if is_active || is_sel {
                [accent_f[0], accent_f[1], accent_f[2], 0.75]
            } else {
                [1.0, 1.0, 1.0, 0.16]
            };
            canvas.blend_rounded_glass_rect(rr, 6.0, bg, rim);

            let badge = if furryties_theme::is_video_wallpaper_ext(path) {
                "[LIVE]"
            } else {
                "[IMG] "
            };
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("wallpaper");
            let active_tag = if is_active { "  * ACTIVE" } else { "" };
            let label = format!("{badge} {fname}{active_tag}");
            let max_c = ((rr.width - 16.0).max(8.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (rr.x + 8.0) as i32,
                (rr.y + 7.0) as i32,
                &clip_chars(&label, max_c),
                1,
                if is_active { [252, 253, 255] } else { [224, 230, 245] },
                rr,
            );
        }

        // Section 2: Matugen HCT Theme Presets
        canvas.draw_text_5x7_clipped(
            (rect.x + 12.0) as i32,
            (rect.y + 182.0) as i32,
            "MATUGEN HCT LIQUID GLASS PRESETS",
            1,
            theme.accent_rgb,
            rect,
        );
        for (idx, preset) in THEME_PRESETS.iter().enumerate() {
            let br = Self::preset_rect(rect, idx);
            let is_cur = theme.seed_hex.eq_ignore_ascii_case(preset.seed_hex)
                && theme.dark_mode == preset.dark_mode;
            let fill = if is_cur {
                [
                    preset.swatch_rgb[0] as f32 / 255.0,
                    preset.swatch_rgb[1] as f32 / 255.0,
                    preset.swatch_rgb[2] as f32 / 255.0,
                    0.50,
                ]
            } else {
                [1.0, 1.0, 1.0, 0.08]
            };
            canvas.blend_rounded_glass_rect(br, 7.0, fill, [1.0, 1.0, 1.0, 0.24]);
            // Color swatch dot
            canvas.blend_rounded_glass_rect(
                Rect::new(br.x + 6.0, br.y + 8.0, 12.0, 12.0),
                6.0,
                [
                    preset.swatch_rgb[0] as f32 / 255.0,
                    preset.swatch_rgb[1] as f32 / 255.0,
                    preset.swatch_rgb[2] as f32 / 255.0,
                    0.95,
                ],
                [1.0, 1.0, 1.0, 0.45],
            );
            let max_c = ((br.width - 26.0).max(6.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (br.x + 22.0) as i32,
                (br.y + 10.0) as i32,
                &clip_chars(preset.name, max_c),
                1,
                [242, 244, 252],
                br,
            );
        }

        // Section 3: Network & System Status card
        let net_top = rect.y + 272.0;
        let net_h = (rect.y + rect.height - net_top - 26.0).max(56.0);
        if net_top + 40.0 < rect.y + rect.height {
            let net_card = Rect::new(rect.x + 12.0, net_top, (rect.width - 24.0).max(60.0), net_h);
            canvas.blend_rounded_glass_rect(
                net_card,
                10.0,
                [0.08, 0.09, 0.14, 0.88],
                [1.0, 1.0, 1.0, 0.16],
            );
            canvas.draw_text_5x7_clipped(
                (net_card.x + 10.0) as i32,
                (net_card.y + 10.0) as i32,
                "NETWORK & SYSTEM STATUS",
                1,
                theme.accent_rgb,
                net_card,
            );
            let sys_line = format!(
                "HOST: {}   KEYMAP: {}   THEME: {} ({})",
                self.hostname,
                theme.xkb_label,
                theme.seed_hex,
                if theme.dark_mode { "DARK" } else { "LIGHT" }
            );
            let max_c = ((net_card.width - 20.0).max(12.0) / 6.0) as usize;
            canvas.draw_text_5x7_clipped(
                (net_card.x + 10.0) as i32,
                (net_card.y + 28.0) as i32,
                &clip_chars(&sys_line, max_c),
                1,
                [224, 232, 248],
                net_card,
            );
            let net_summary: String = self
                .net_interfaces
                .iter()
                .take(4)
                .map(|(n, s)| format!("{n}:{s}"))
                .collect::<Vec<_>>()
                .join("   ");
            canvas.draw_text_5x7_clipped(
                (net_card.x + 10.0) as i32,
                (net_card.y + 46.0) as i32,
                &clip_chars(&format!("NET: {net_summary}"), max_c),
                1,
                [166, 227, 161],
                net_card,
            );
        }

        // Footer
        let footer = Rect::new(rect.x, rect.y + rect.height - 20.0, rect.width, 20.0);
        canvas.fill_rect_alpha(footer, [0.09, 0.10, 0.16, 0.90]);
        let max_f = ((footer.width - 16.0).max(8.0) / 6.0) as usize;
        canvas.draw_text_5x7_clipped(
            (footer.x + 8.0) as i32,
            (footer.y + 6.0) as i32,
            &clip_chars(&self.status_msg, max_f),
            1,
            [176, 188, 214],
            footer,
        );
    }

    fn handle_key(&mut self, key: u16, _mods: Modifiers, _ch: Option<char>) -> AppCommand {
        match key {
            KEY_UP => {
                if self.selected_wp > 0 {
                    self.selected_wp -= 1;
                }
                AppCommand::None
            }
            KEY_DOWN => {
                if self.selected_wp + 1 < self.wallpapers.len() {
                    self.selected_wp += 1;
                }
                AppCommand::None
            }
            KEY_ENTER | KEY_KPENTER => {
                if let Some(wp) = self.wallpapers.get(self.selected_wp).cloned() {
                    self.status_msg = format!("Applied wallpaper {}", wp.display());
                    return AppCommand::SetWallpaper(wp);
                }
                AppCommand::None
            }
            _ => AppCommand::None,
        }
    }

    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand {
        let max_wp = 6usize.min(self.wallpapers.len());
        for idx in 0..max_wp {
            if point_in_rect(Self::wallpaper_row_rect(rect, idx), x, y) {
                self.selected_wp = idx;
                let wp = self.wallpapers[idx].clone();
                self.status_msg = format!("Applied wallpaper {}", wp.display());
                return AppCommand::SetWallpaper(wp);
            }
        }
        for (idx, preset) in THEME_PRESETS.iter().enumerate() {
            if point_in_rect(Self::preset_rect(rect, idx), x, y) {
                self.status_msg = format!("Applied preset {} ({})", preset.name, preset.seed_hex);
                return AppCommand::ApplyThemePreset {
                    seed_hex: preset.seed_hex.to_string(),
                    dark_mode: preset.dark_mode,
                };
            }
        }
        AppCommand::None
    }

    fn tick(&mut self) -> bool {
        if self.last_net_refresh.elapsed() >= Duration::from_secs(3) {
            self.refresh_network();
            return true;
        }
        false
    }
}

fn read_hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "furryties".into())
}
