//! GTK4 / Libadwaita `@define-color` CSS and Qt6 / KDE `.colors` exporters
//! ensuring third-party Linux applications harmonize with the active FurrytiesOS theme.

use crate::color::Srgb;
use crate::palette::ThemeScheme;

/// Exports a Libadwaita / GTK4 `gtk.css` stylesheet defining all named accent,
/// window, view, headerbar, card, and popover colors.
pub fn export_gtk4_css(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    format!(
        "/* FurrytiesOS GTK4 / Libadwaita Theme (seed: {seed}) */\n\
         @define-color accent_color {primary};\n\
         @define-color accent_bg_color {primary};\n\
         @define-color accent_fg_color {on_primary};\n\
         @define-color destructive_color {error};\n\
         @define-color destructive_bg_color {error};\n\
         @define-color destructive_fg_color {on_error};\n\
         @define-color success_color {success};\n\
         @define-color success_bg_color {success};\n\
         @define-color success_fg_color {surface};\n\
         @define-color warning_color {warning};\n\
         @define-color warning_bg_color {warning};\n\
         @define-color warning_fg_color {surface};\n\
         @define-color error_color {error};\n\
         @define-color error_bg_color {error_container};\n\
         @define-color error_fg_color {on_error_container};\n\
         @define-color window_bg_color {surface};\n\
         @define-color window_fg_color {on_surface};\n\
         @define-color view_bg_color {surface_low};\n\
         @define-color view_fg_color {on_surface};\n\
         @define-color headerbar_bg_color {surface_container};\n\
         @define-color headerbar_fg_color {on_surface};\n\
         @define-color headerbar_border_color {outline_variant};\n\
         @define-color headerbar_backdrop_color {surface_low};\n\
         @define-color sidebar_bg_color {surface_low};\n\
         @define-color sidebar_fg_color {on_surface};\n\
         @define-color card_bg_color {surface_container};\n\
         @define-color card_fg_color {on_surface};\n\
         @define-color popover_bg_color {surface_high};\n\
         @define-color popover_fg_color {on_surface};\n\
         @define-color dialog_bg_color {surface_high};\n\
         @define-color dialog_fg_color {on_surface};\n\
         @define-color shade_color rgba(0, 0, 0, 0.36);\n",
        seed = scheme.seed.to_hex(),
        primary = t.primary.to_hex(),
        on_primary = t.on_primary.to_hex(),
        error = t.error.to_hex(),
        on_error = t.on_error.to_hex(),
        error_container = t.error_container.to_hex(),
        on_error_container = t.on_error_container.to_hex(),
        success = t.success.to_hex(),
        warning = t.warning.to_hex(),
        surface = t.surface.to_hex(),
        on_surface = t.on_surface.to_hex(),
        surface_low = t.surface_container_low.to_hex(),
        surface_container = t.surface_container.to_hex(),
        surface_high = t.surface_container_high.to_hex(),
        outline_variant = t.outline_variant.to_hex(),
    )
}

/// Exports a Qt6 / KDE Plasma `.colors` INI palette file.
pub fn export_qt_colors(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let rgb = |c: Srgb| format!("{},{},{}", c.r, c.g, c.b);
    format!(
        "[General]\n\
         Name=FurrytiesOS Dynamic ({seed})\n\
         ColorScheme=FurrytiesDynamic\n\n\
         [Colors:Window]\n\
         BackgroundNormal={win_bg}\n\
         BackgroundAlternate={win_alt}\n\
         ForegroundNormal={win_fg}\n\
         ForegroundInactive={win_muted}\n\
         DecorationFocus={accent}\n\
         DecorationHover={secondary}\n\n\
         [Colors:View]\n\
         BackgroundNormal={view_bg}\n\
         BackgroundAlternate={win_bg}\n\
         ForegroundNormal={win_fg}\n\
         ForegroundLink={accent}\n\
         ForegroundNegative={err}\n\
         ForegroundPositive={ok}\n\
         ForegroundNeutral={warn}\n\n\
         [Colors:Button]\n\
         BackgroundNormal={btn_bg}\n\
         ForegroundNormal={win_fg}\n\
         DecorationFocus={accent}\n\n\
         [Colors:Selection]\n\
         BackgroundNormal={sel_bg}\n\
         ForegroundNormal={sel_fg}\n",
        seed = scheme.seed.to_hex(),
        win_bg = rgb(t.surface),
        win_alt = rgb(t.surface_container),
        win_fg = rgb(t.on_surface),
        win_muted = rgb(t.on_surface_variant),
        accent = rgb(t.primary),
        secondary = rgb(t.secondary),
        view_bg = rgb(t.surface_container_low),
        err = rgb(t.error),
        ok = rgb(t.success),
        warn = rgb(t.warning),
        btn_bg = rgb(t.surface_container_high),
        sel_bg = rgb(t.primary_container),
        sel_fg = rgb(t.on_primary_container),
    )
}
