//! Terminal color exporters:
//! - Full 256-color xterm palette (harmonized ANSI 0..15 + 6x6x6 cube + 24-step gray ramp)
//! - OSC 4/10/11/12 live-reload escape sequences for running PTYs
//! - Furryties Term TOML, Kitty `.conf`, Alacritty TOML, and Foot `.ini`

use crate::color::Srgb;
use crate::palette::ThemeScheme;
use std::fmt::Write;

/// Builds the complete 256-color xterm palette with indices `0..16` set from the
/// scheme's harmonized ANSI 16 table, `16..232` from the 6x6x6 color cube, and
/// `232..256` from the 24-step grayscale ramp.
pub fn export_ansi_256_table(scheme: &ThemeScheme) -> [Srgb; 256] {
    let mut table = [Srgb::BLACK; 256];
    table[..16].copy_from_slice(&scheme.ansi_16);

    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let mut idx = 16usize;
    for &r in &LEVELS {
        for &g in &LEVELS {
            for &b in &LEVELS {
                table[idx] = Srgb::new(r, g, b);
                idx += 1;
            }
        }
    }

    for step in 0..24u8 {
        let v = 8 + step * 10;
        table[232 + step as usize] = Srgb::new(v, v, v);
    }

    table
}

/// Generates xterm OSC 4 / 10 / 11 / 12 escape sequences for zero-restart live
/// palette injection into open terminals (`/dev/pts/*`).
pub fn export_osc_sequences(scheme: &ThemeScheme) -> String {
    let mut out = String::with_capacity(512);
    for (i, c) in scheme.ansi_16.iter().enumerate() {
        let _ = write!(
            out,
            "\x1b]4;{};rgb:{:02x}/{:02x}/{:02x}\x1b\\",
            i, c.r, c.g, c.b
        );
    }
    let fg = scheme.tokens.on_surface;
    let bg = scheme.tokens.surface;
    let cur = scheme.tokens.primary;
    let _ = write!(
        out,
        "\x1b]10;rgb:{:02x}/{:02x}/{:02x}\x1b\\",
        fg.r, fg.g, fg.b
    );
    let _ = write!(
        out,
        "\x1b]11;rgb:{:02x}/{:02x}/{:02x}\x1b\\",
        bg.r, bg.g, bg.b
    );
    let _ = write!(
        out,
        "\x1b]12;rgb:{:02x}/{:02x}/{:02x}\x1b\\",
        cur.r, cur.g, cur.b
    );
    out
}

/// Exports native `furryties-term` TOML color & Liquid Glass configuration.
pub fn export_furryties_term_toml(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "# Furryties Term Matugen HCT Theme (seed {})", scheme.seed.to_hex());
    let _ = writeln!(out, "[colors]");
    let _ = writeln!(out, "background = \"{}\"", t.surface.to_hex());
    let _ = writeln!(out, "foreground = \"{}\"", t.on_surface.to_hex());
    let _ = writeln!(out, "cursor = \"{}\"", t.primary.to_hex());
    let _ = writeln!(out, "cursor_text = \"{}\"", t.on_primary.to_hex());
    let _ = writeln!(out, "selection_bg = \"{}\"", t.primary_container.to_hex());
    let _ = writeln!(out, "selection_fg = \"{}\"", t.on_primary_container.to_hex());
    let _ = writeln!(out, "tab_active_bg = \"{}\"", t.surface_container_high.to_hex());
    let _ = writeln!(out, "tab_inactive_bg = \"{}\"", t.surface_container_low.to_hex());
    let _ = writeln!(out, "split_border = \"{}\"", t.outline_variant.to_hex());
    let _ = writeln!(out, "split_border_focused = \"{}\"", t.primary.to_hex());
    let _ = writeln!(out, "\n[colors.ansi]");
    for (i, c) in scheme.ansi_16.iter().enumerate() {
        let _ = writeln!(out, "color{i} = \"{}\"", c.to_hex());
    }
    out
}

/// Exports Kitty terminal `.conf` theme snippet.
pub fn export_kitty_conf(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "# FurrytiesOS Kitty Theme (seed {})", scheme.seed.to_hex());
    let _ = writeln!(out, "foreground {}", t.on_surface.to_hex());
    let _ = writeln!(out, "background {}", t.surface.to_hex());
    let _ = writeln!(out, "cursor {}", t.primary.to_hex());
    let _ = writeln!(out, "cursor_text_color {}", t.on_primary.to_hex());
    let _ = writeln!(out, "selection_foreground {}", t.on_primary_container.to_hex());
    let _ = writeln!(out, "selection_background {}", t.primary_container.to_hex());
    let _ = writeln!(out, "url_color {}", t.tertiary.to_hex());
    let _ = writeln!(out, "active_border_color {}", t.primary.to_hex());
    let _ = writeln!(out, "inactive_border_color {}", t.outline_variant.to_hex());
    for (i, c) in scheme.ansi_16.iter().enumerate() {
        let _ = writeln!(out, "color{i} {}", c.to_hex());
    }
    out
}

/// Exports Alacritty TOML theme file.
pub fn export_alacritty_toml(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let a = &scheme.ansi_16;
    format!(
        "# FurrytiesOS Alacritty Theme (seed {seed})\n\
         [colors.primary]\n\
         background = \"{bg}\"\n\
         foreground = \"{fg}\"\n\n\
         [colors.cursor]\n\
         text = \"{cur_fg}\"\n\
         cursor = \"{cur_bg}\"\n\n\
         [colors.selection]\n\
         text = \"{sel_fg}\"\n\
         background = \"{sel_bg}\"\n\n\
         [colors.normal]\n\
         black = \"{n0}\"\nred = \"{n1}\"\ngreen = \"{n2}\"\nyellow = \"{n3}\"\n\
         blue = \"{n4}\"\nmagenta = \"{n5}\"\ncyan = \"{n6}\"\nwhite = \"{n7}\"\n\n\
         [colors.bright]\n\
         black = \"{b0}\"\nred = \"{b1}\"\ngreen = \"{b2}\"\nyellow = \"{b3}\"\n\
         blue = \"{b4}\"\nmagenta = \"{b5}\"\ncyan = \"{b6}\"\nwhite = \"{b7}\"\n",
        seed = scheme.seed.to_hex(),
        bg = t.surface.to_hex(),
        fg = t.on_surface.to_hex(),
        cur_fg = t.on_primary.to_hex(),
        cur_bg = t.primary.to_hex(),
        sel_fg = t.on_primary_container.to_hex(),
        sel_bg = t.primary_container.to_hex(),
        n0 = a[0].to_hex(),
        n1 = a[1].to_hex(),
        n2 = a[2].to_hex(),
        n3 = a[3].to_hex(),
        n4 = a[4].to_hex(),
        n5 = a[5].to_hex(),
        n6 = a[6].to_hex(),
        n7 = a[7].to_hex(),
        b0 = a[8].to_hex(),
        b1 = a[9].to_hex(),
        b2 = a[10].to_hex(),
        b3 = a[11].to_hex(),
        b4 = a[12].to_hex(),
        b5 = a[13].to_hex(),
        b6 = a[14].to_hex(),
        b7 = a[15].to_hex(),
    )
}

/// Exports Foot Wayland terminal `.ini` `[colors]` section.
pub fn export_foot_ini(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let strip = |c: Srgb| format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let mut out = String::with_capacity(512);
    let _ = writeln!(out, "# FurrytiesOS Foot Terminal Theme");
    let _ = writeln!(out, "[colors]");
    let _ = writeln!(out, "background={}", strip(t.surface));
    let _ = writeln!(out, "foreground={}", strip(t.on_surface));
    for i in 0..8 {
        let _ = writeln!(out, "regular{i}={}", strip(scheme.ansi_16[i]));
    }
    for i in 0..8 {
        let _ = writeln!(out, "bright{i}={}", strip(scheme.ansi_16[8 + i]));
    }
    out
}
