//! SGR (Select Graphic Rendition) parser, bitpacked cell attributes, underline
//! styles, xterm-256 color cube + grayscale ramp, TrueColor RGB, and live
//! Material You 3 `ThemeTokens` ANSI-16 palette synchronization.

use furryties_ipc::types::ThemeTokens;

/// Underline decoration style (`CSI 4:Ps m` Kitty/VTE extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnderlineStyle {
    #[default]
    None,
    Straight,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// Bitpacked SGR attribute flags stored per terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellFlags(pub u16);

impl CellFlags {
    pub const BOLD: u16 = 1 << 0;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const BLINK: u16 = 1 << 3;
    pub const INVERSE: u16 = 1 << 4;
    pub const HIDDEN: u16 = 1 << 5;
    pub const STRIKETHROUGH: u16 = 1 << 6;
    pub const WIDE_CHAR: u16 = 1 << 7;
    pub const WIDE_SPACER: u16 = 1 << 8;

    #[inline]
    pub fn contains(self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    #[inline]
    pub fn set(&mut self, bit: u16, on: bool) {
        if on {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }
}

/// Terminal color specification before palette resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TermColor {
    #[default]
    DefaultFg,
    DefaultBg,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// Active SGR pen state applied to newly printed cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SgrState {
    pub fg: TermColor,
    pub bg: TermColor,
    pub underline_color: Option<TermColor>,
    pub flags: CellFlags,
    pub underline: UnderlineStyle,
}

impl Default for SgrState {
    fn default() -> Self {
        Self {
            fg: TermColor::DefaultFg,
            bg: TermColor::DefaultBg,
            underline_color: None,
            flags: CellFlags::default(),
            underline: UnderlineStyle::None,
        }
    }
}

impl SgrState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Parses a flattened SGR parameter slice (`CSI Ps ; ... m`).
    pub fn apply_params(&mut self, params: &[u16]) {
        if params.is_empty() {
            self.reset();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            match params[i] {
                0 => self.reset(),
                1 => self.flags.set(CellFlags::BOLD, true),
                2 => self.flags.set(CellFlags::DIM, true),
                3 => self.flags.set(CellFlags::ITALIC, true),
                4 => self.underline = UnderlineStyle::Straight,
                5 | 6 => self.flags.set(CellFlags::BLINK, true),
                7 => self.flags.set(CellFlags::INVERSE, true),
                8 => self.flags.set(CellFlags::HIDDEN, true),
                9 => self.flags.set(CellFlags::STRIKETHROUGH, true),
                21 => self.underline = UnderlineStyle::Double,
                22 => {
                    self.flags.set(CellFlags::BOLD, false);
                    self.flags.set(CellFlags::DIM, false);
                }
                23 => self.flags.set(CellFlags::ITALIC, false),
                24 => self.underline = UnderlineStyle::None,
                25 => self.flags.set(CellFlags::BLINK, false),
                27 => self.flags.set(CellFlags::INVERSE, false),
                28 => self.flags.set(CellFlags::HIDDEN, false),
                29 => self.flags.set(CellFlags::STRIKETHROUGH, false),
                30..=37 => self.fg = TermColor::Indexed((params[i] - 30) as u8),
                38 => {
                    if let Some((col, consumed)) = parse_extended_color(&params[i + 1..]) {
                        self.fg = col;
                        i += consumed;
                    }
                }
                39 => self.fg = TermColor::DefaultFg,
                40..=47 => self.bg = TermColor::Indexed((params[i] - 40) as u8),
                48 => {
                    if let Some((col, consumed)) = parse_extended_color(&params[i + 1..]) {
                        self.bg = col;
                        i += consumed;
                    }
                }
                49 => self.bg = TermColor::DefaultBg,
                58 => {
                    if let Some((col, consumed)) = parse_extended_color(&params[i + 1..]) {
                        self.underline_color = Some(col);
                        i += consumed;
                    }
                }
                59 => self.underline_color = None,
                90..=97 => self.fg = TermColor::Indexed((params[i] - 90 + 8) as u8),
                100..=107 => self.bg = TermColor::Indexed((params[i] - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }

    /// Handles colon-delimited subparameters (e.g. `4:3` curly underline, `38:2::r:g:b`).
    pub fn apply_vte_params(&mut self, params: &vte::Params) {
        if params.is_empty() {
            self.reset();
            return;
        }
        let groups: Vec<&[u16]> = params.iter().collect();
        let mut idx = 0;
        while idx < groups.len() {
            let group = groups[idx];
            if group.len() > 1 {
                match group[0] {
                    4 => {
                        self.underline = match group[1] {
                            0 => UnderlineStyle::None,
                            1 => UnderlineStyle::Straight,
                            2 => UnderlineStyle::Double,
                            3 => UnderlineStyle::Curly,
                            4 => UnderlineStyle::Dotted,
                            5 => UnderlineStyle::Dashed,
                            _ => UnderlineStyle::Straight,
                        };
                    }
                    38 | 48 | 58 => {
                        let target = group[0];
                        let color = if group.get(1) == Some(&5) && group.len() >= 3 {
                            Some(TermColor::Indexed(group[2] as u8))
                        } else if group.get(1) == Some(&2) && group.len() >= 6 {
                            // `38:2:colorspace:r:g:b`
                            Some(TermColor::Rgb(group[3] as u8, group[4] as u8, group[5] as u8))
                        } else if group.get(1) == Some(&2) && group.len() >= 5 {
                            Some(TermColor::Rgb(group[2] as u8, group[3] as u8, group[4] as u8))
                        } else {
                            None
                        };
                        if let Some(c) = color {
                            match target {
                                38 => self.fg = c,
                                48 => self.bg = c,
                                _ => self.underline_color = Some(c),
                            }
                        }
                    }
                    _ => self.apply_params(group),
                }
                idx += 1;
            } else {
                // Collect contiguous single-element groups for semicolon-delimited 38;5;n / 38;2;r;g;b
                let mut flat = Vec::new();
                while idx < groups.len() && groups[idx].len() <= 1 {
                    flat.push(groups[idx].first().copied().unwrap_or(0));
                    idx += 1;
                }
                self.apply_params(&flat);
            }
        }
    }
}

fn parse_extended_color(rest: &[u16]) -> Option<(TermColor, usize)> {
    match rest.first().copied()? {
        5 if rest.len() >= 2 => Some((TermColor::Indexed(rest[1] as u8), 2)),
        2 if rest.len() >= 4 => Some((
            TermColor::Rgb(rest[1] as u8, rest[2] as u8, rest[3] as u8),
            4,
        )),
        _ => None,
    }
}

/// Complete 256-color terminal palette with live Material You 3 `ThemeTokens` sync.
#[derive(Debug, Clone)]
pub struct Palette256 {
    pub default_fg: [u8; 3],
    pub default_bg: [u8; 3],
    pub cursor_color: [u8; 3],
    pub colors: [[u8; 3]; 256],
}

impl Palette256 {
    pub fn from_theme(theme: &ThemeTokens) -> Self {
        let mut colors = [[0u8; 3]; 256];
        for (i, hex) in theme.ansi_16.iter().enumerate() {
            colors[i] = parse_hex_rgb(hex).unwrap_or([230, 225, 229]);
        }
        // 6x6x6 xterm color cube (16..231)
        const STEPS: [u8; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
        for i in 0..216usize {
            let r = STEPS[(i / 36) % 6];
            let g = STEPS[(i / 6) % 6];
            let b = STEPS[i % 6];
            colors[16 + i] = [r, g, b];
        }
        // 24-step grayscale ramp (232..255)
        for i in 0..24usize {
            let v = (8 + i * 10) as u8;
            colors[232 + i] = [v, v, v];
        }
        Self {
            default_fg: parse_hex_rgb(&theme.on_surface).unwrap_or([230, 225, 229]),
            default_bg: parse_hex_rgb(&theme.surface).unwrap_or([16, 17, 22]),
            cursor_color: parse_hex_rgb(&theme.primary).unwrap_or([208, 188, 255]),
            colors,
        }
    }

    pub fn resolve(&self, color: TermColor, is_bg: bool) -> [u8; 3] {
        match color {
            TermColor::DefaultFg => self.default_fg,
            TermColor::DefaultBg => self.default_bg,
            TermColor::Indexed(i) => self.colors[i as usize],
            TermColor::Rgb(r, g, b) => [r, g, b],
        }
        .into_resolved(is_bg)
    }

    pub fn set_indexed(&mut self, index: u8, rgb: [u8; 3]) {
        self.colors[index as usize] = rgb;
    }
}

impl Default for Palette256 {
    fn default() -> Self {
        Self::from_theme(&ThemeTokens::default())
    }
}

trait ResolveExt {
    fn into_resolved(self, _is_bg: bool) -> [u8; 3];
}

impl ResolveExt for [u8; 3] {
    fn into_resolved(self, _is_bg: bool) -> [u8; 3] {
        self
    }
}

/// Parses `#RRGGBB` or `rgb:rr/gg/bb` color strings into `[u8; 3]`.
pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b]);
        }
    }
    if let Some(rgb) = trimmed.strip_prefix("rgb:") {
        let mut parts = rgb.split('/');
        let r = parse_x11_channel(parts.next()?)?;
        let g = parse_x11_channel(parts.next()?)?;
        let b = parse_x11_channel(parts.next()?)?;
        return Some([r, g, b]);
    }
    None
}

fn parse_x11_channel(ch: &str) -> Option<u8> {
    match ch.len() {
        2 => u8::from_str_radix(ch, 16).ok(),
        4 => u8::from_str_radix(&ch[0..2], 16).ok(),
        _ => None,
    }
}
