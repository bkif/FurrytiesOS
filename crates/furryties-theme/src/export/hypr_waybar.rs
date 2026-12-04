//! Compositor variable definitions, Waybar CSS, Neovim Lua colorscheme, and
//! Starship prompt TOML exporters.

use crate::color::Srgb;
use crate::glass::compute_glass_uniforms;
use crate::palette::ThemeScheme;

/// Exports Furryties Compositor / Hyprland-compatible variable definitions (`compositor.conf`).
pub fn export_compositor_conf(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let glass = compute_glass_uniforms(scheme);
    let rgba_hex = |c: Srgb, a: u8| format!("rgba({:02x}{:02x}{:02x}{:02x})", c.r, c.g, c.b, a);
    format!(
        "# FurrytiesOS Compositor / Hyprland Liquid Glass Theme Variables (seed: {seed})\n\
         $furryties_primary = {p}\n\
         $furryties_secondary = {s}\n\
         $furryties_tertiary = {ter}\n\
         $furryties_surface = {surf}\n\
         $furryties_surface_container = {sc}\n\
         $furryties_on_surface = {onsurf}\n\
         $furryties_outline = {outline}\n\
         $furryties_error = {err}\n\
         $furryties_glass_tint = {glass_tint}\n\
         $furryties_glass_rim_bright = rgba(ffffff47)\n\
         $furryties_glass_rim_soft = rgba(ffffff14)\n\
         $furryties_glass_shadow = rgba(0507126e)\n\
         $furryties_border_active = {p} {ter} 45deg\n\
         $furryties_border_inactive = {out_dim}\n\
         $furryties_blur_radius = {blur:.1}\n\
         $furryties_kawase_passes = {passes}\n\
         $furryties_vibrancy = 0.25\n\
         $furryties_corner_radius = {rad:.1}\n",
        seed = scheme.seed.to_hex(),
        p = rgba_hex(t.primary, 0xFF),
        s = rgba_hex(t.secondary, 0xFF),
        ter = rgba_hex(t.tertiary, 0xFF),
        surf = rgba_hex(t.surface, 0xE6),
        sc = rgba_hex(t.surface_container, 0xCC),
        onsurf = rgba_hex(t.on_surface, 0xFF),
        outline = rgba_hex(t.outline, 0xCC),
        err = rgba_hex(t.error, 0xFF),
        glass_tint = rgba_hex(t.surface_container, 0x3D),
        out_dim = rgba_hex(t.outline_variant, 0x44),
        blur = glass.blur_radius,
        passes = glass.kawase_passes,
        rad = glass.corner_radius,
    )
}

/// Exports Waybar-compatible `@define-color` CSS definitions.
pub fn export_waybar_css(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    format!(
        "/* FurrytiesOS Waybar / Shell Bar Palette (seed: {seed}) */\n\
         @define-color furryties_bg {bg};\n\
         @define-color furryties_surface {surf};\n\
         @define-color furryties_fg {fg};\n\
         @define-color furryties_fg_muted {muted};\n\
         @define-color furryties_primary {primary};\n\
         @define-color furryties_secondary {secondary};\n\
         @define-color furryties_tertiary {tertiary};\n\
         @define-color furryties_border {outline};\n\
         @define-color furryties_error {error};\n\
         @define-color furryties_success {success};\n\
         @define-color furryties_warning {warning};\n",
        seed = scheme.seed.to_hex(),
        bg = t.surface.to_css_rgba(0.72),
        surf = t.surface_container.to_css_rgba(0.84),
        fg = t.on_surface.to_hex(),
        muted = t.on_surface_variant.to_hex(),
        primary = t.primary.to_hex(),
        secondary = t.secondary.to_hex(),
        tertiary = t.tertiary.to_hex(),
        outline = t.outline_variant.to_hex(),
        error = t.error.to_hex(),
        success = t.success.to_hex(),
        warning = t.warning.to_hex(),
    )
}

/// Exports a self-contained Neovim Lua highlight module matching Furryties Code & Furryties Term.
pub fn export_neovim_lua(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    format!(
        "-- FurrytiesOS Dynamic Neovim Colorscheme (seed: {seed})\n\
         local M = {{}}\n\
         M.palette = {{\n\
           bg = \"{bg}\",\n\
           bg_alt = \"{bg_alt}\",\n\
           fg = \"{fg}\",\n\
           fg_muted = \"{muted}\",\n\
           primary = \"{primary}\",\n\
           secondary = \"{secondary}\",\n\
           tertiary = \"{tertiary}\",\n\
           error = \"{err}\",\n\
           warning = \"{warn}\",\n\
           success = \"{ok}\",\n\
           info = \"{info}\",\n\
           selection = \"{sel}\",\n\
           border = \"{border}\",\n\
         }}\n\
         function M.apply()\n\
           local p = M.palette\n\
           local set = vim.api.nvim_set_hl\n\
           set(0, \"Normal\", {{ fg = p.fg, bg = p.bg }})\n\
           set(0, \"NormalFloat\", {{ fg = p.fg, bg = p.bg_alt }})\n\
           set(0, \"Comment\", {{ fg = p.fg_muted, italic = true }})\n\
           set(0, \"Keyword\", {{ fg = p.primary, bold = true }})\n\
           set(0, \"Function\", {{ fg = p.info }})\n\
           set(0, \"String\", {{ fg = p.success }})\n\
           set(0, \"Type\", {{ fg = p.tertiary }})\n\
           set(0, \"Constant\", {{ fg = p.warning }})\n\
           set(0, \"Visual\", {{ bg = p.selection }})\n\
           set(0, \"DiagnosticError\", {{ fg = p.error }})\n\
           set(0, \"DiagnosticWarn\", {{ fg = p.warning }})\n\
           set(0, \"DiagnosticInfo\", {{ fg = p.info }})\n\
         end\n\
         return M\n",
        seed = scheme.seed.to_hex(),
        bg = t.surface.to_hex(),
        bg_alt = t.surface_container.to_hex(),
        fg = t.on_surface.to_hex(),
        muted = t.on_surface_variant.to_hex(),
        primary = t.primary.to_hex(),
        secondary = t.secondary.to_hex(),
        tertiary = t.tertiary.to_hex(),
        err = t.error.to_hex(),
        warn = t.warning.to_hex(),
        ok = t.success.to_hex(),
        info = t.info.to_hex(),
        sel = t.primary_container.to_hex(),
        border = t.outline_variant.to_hex(),
    )
}

/// Exports a Starship shell prompt `[palettes.furryties]` TOML table.
pub fn export_starship_toml(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    format!(
        "palette = \"furryties\"\n\n\
         [palettes.furryties]\n\
         primary = \"{}\"\n\
         secondary = \"{}\"\n\
         tertiary = \"{}\"\n\
         surface = \"{}\"\n\
         on_surface = \"{}\"\n\
         success = \"{}\"\n\
         warning = \"{}\"\n\
         error = \"{}\"\n",
        t.primary.to_hex(),
        t.secondary.to_hex(),
        t.tertiary.to_hex(),
        t.surface_container.to_hex(),
        t.on_surface.to_hex(),
        t.success.to_hex(),
        t.warning.to_hex(),
        t.error.to_hex(),
    )
}
