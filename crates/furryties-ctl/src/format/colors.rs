//! ANSI truecolor styling, hex swatches, progress bars, and contrast badges for `furryties-ctl`.

/// Controls whether ANSI escape codes are emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorConfig {
    pub enabled: bool,
}

impl ColorConfig {
    pub fn auto(no_color_flag: bool) -> Self {
        let env_no_color = std::env::var_os("NO_COLOR").is_some();
        Self {
            enabled: !no_color_flag && !env_no_color,
        }
    }

    pub fn enabled() -> Self {
        Self { enabled: true }
    }

    pub fn disabled() -> Self {
        Self { enabled: false }
    }

    pub fn bold(&self, text: &str) -> String {
        if self.enabled {
            format!("\x1b[1m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn dim(&self, text: &str) -> String {
        if self.enabled {
            format!("\x1b[2m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn fg_hex(&self, hex: &str, text: &str) -> String {
        if !self.enabled {
            return text.to_string();
        }
        if let Some((r, g, b)) = parse_hex_rgb(hex) {
            format!("\x1b[38;2;{r};{g};{b}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    /// Renders a visual color swatch (`██ #RRGGBB`) for theme palette inspection.
    pub fn swatch(&self, hex: &str) -> String {
        if !self.enabled {
            return format!("[{hex}]");
        }
        if let Some((r, g, b)) = parse_hex_rgb(hex) {
            format!("\x1b[38;2;{r};{g};{b}m██\x1b[0m {hex}")
        } else {
            format!("?? {hex}")
        }
    }

    /// Renders a fixed-width Unicode bar gauge (`[██████░░░░] 62.0%`).
    pub fn bar(&self, ratio: f32, width: usize) -> String {
        let clamped = ratio.clamp(0.0, 1.0);
        let filled = ((clamped * width as f32).round() as usize).min(width);
        let empty = width.saturating_sub(filled);
        let fill_str = "█".repeat(filled);
        let empty_str = "░".repeat(empty);
        if !self.enabled {
            return format!("[{fill_str}{empty_str}]");
        }
        let color = if clamped >= 0.85 {
            "#F28B82"
        } else if clamped >= 0.65 {
            "#FDD663"
        } else {
            "#81C995"
        };
        format!("[{}{}]", self.fg_hex(color, &fill_str), self.dim(&empty_str))
    }

    pub fn status_badge(&self, ok: bool, ok_label: &str, fail_label: &str) -> String {
        if ok {
            self.fg_hex("#81C995", ok_label)
        } else {
            self.fg_hex("#F28B82", fail_label)
        }
    }
}

/// Parses `#RRGGBB` or `RRGGBB` into `(r, g, b)`.
pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some((r, g, b))
}
