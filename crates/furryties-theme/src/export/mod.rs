//! Multi-target FurrytiesOS theme exporters:
//! - `json`: Matugen JSON & W3C Design Tokens JSON
//! - `css`: CSS3 custom properties & Liquid Glass backdrop rules
//! - `terminal`: ANSI 16/256 tables, OSC live-reload sequences, Furryties Term / Kitty / Alacritty / Foot configs
//! - `gtk`: GTK4 / Libadwaita `@define-color` CSS & Qt6/KDE `.colors`
//! - `hypr_waybar`: Compositor variables, Waybar CSS, Neovim Lua, and Starship prompt TOML

pub mod css;
pub mod gtk;
pub mod hypr_waybar;
pub mod json;
pub mod terminal;

use crate::palette::ThemeScheme;
use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};

pub use css::{export_css, export_css as to_css};
pub use gtk::{export_gtk4_css, export_qt_colors};
pub use hypr_waybar::{
    export_compositor_conf, export_neovim_lua, export_starship_toml, export_waybar_css,
};
pub use json::{export_design_tokens_json, export_json, export_json as to_json};
pub use terminal::{
    export_alacritty_toml, export_ansi_256_table, export_ansi_256_table as generate_ansi_256,
    export_foot_ini, export_kitty_conf, export_furryties_term_toml, export_osc_sequences,
};

/// Result of writing a full FurrytiesOS theme bundle to a target directory.
#[derive(Debug, Clone)]
pub struct ExportManifest {
    pub output_dir: PathBuf,
    pub files_written: Vec<PathBuf>,
}

/// Renders and writes all standard FurrytiesOS theme artifacts into `dir` atomically.
pub fn write_full_theme_bundle(scheme: &ThemeScheme, dir: &Path) -> Result<ExportManifest> {
    fs::create_dir_all(dir)?;
    let artifacts: [(&str, String); 11] = [
        ("theme.json", export_json(scheme)?),
        ("design-tokens.json", export_design_tokens_json(scheme)?),
        ("theme.css", export_css(scheme)),
        ("gtk4.css", export_gtk4_css(scheme)),
        ("furryties.colors", export_qt_colors(scheme)),
        ("furryties-term.toml", export_furryties_term_toml(scheme)),
        ("kitty.conf", export_kitty_conf(scheme)),
        ("alacritty.toml", export_alacritty_toml(scheme)),
        ("compositor.conf", export_compositor_conf(scheme)),
        ("waybar.css", export_waybar_css(scheme)),
        ("furryties-nvim.lua", export_neovim_lua(scheme)),
    ];

    let mut files_written = Vec::with_capacity(artifacts.len());
    for (filename, content) in artifacts {
        let path = dir.join(filename);
        fs::write(&path, content)?;
        files_written.push(path);
    }

    Ok(ExportManifest {
        output_dir: dir.to_path_buf(),
        files_written,
    })
}
