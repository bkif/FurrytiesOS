//! `furryties-settings` CLI & Liquid Glass Settings Center launcher.

use anyhow::{Context, Result};
use clap::Parser;
use furryties_ipc::client::IpcClient;
use furryties_ipc::protocol::WireFormat;
use furryties_ipc::{resolve_compositor_socket_path, resolve_daemon_socket_path};
use furryties_settings::schema::FurrytiesSettings;
use furryties_settings::search::{search_settings, SettingsPage};
use furryties_settings::tuner::GlassTuner;
use furryties_settings::SettingsApp;
use furryties_ui::math::Vec2;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "furryties-settings",
    version,
    about = "FurrytiesOS System Settings & Live Liquid Glass Shader Tuner"
)]
struct Cli {
    /// Open directly to a specific page (appearance, displays, keyboard, network, bluetooth, sound, profiles, about)
    #[arg(long)]
    page: Option<String>,

    /// Path to settings JSON file (defaults to ~/.config/furryties/settings.json)
    #[arg(long)]
    config: Option<PathBuf>,

    /// Apply a named Liquid Glass material preset (frosted-obsidian, crystal-daylight, ultra-clear, deep-focus, gaming-hud, high-contrast)
    #[arg(long)]
    preset: Option<String>,

    /// Search settings catalog for a query and exit
    #[arg(long)]
    search: Option<String>,

    /// Reset a specific section (or 'all') back to defaults
    #[arg(long)]
    reset: Option<String>,

    /// Export active settings JSON to a file (or stdout if '-')
    #[arg(long)]
    export: Option<String>,

    /// Import and validate settings from a JSON file
    #[arg(long)]
    import: Option<PathBuf>,

    /// List available Liquid Glass presets
    #[arg(long)]
    list_presets: bool,

    /// List bundled FurrytiesOS wallpapers from the configured wallpaper directory
    #[arg(long)]
    list_wallpapers: bool,

    /// Switch active desktop wallpaper, regenerate Matugen HCT palette, and notify compositor/daemon
    #[arg(long)]
    wallpaper: Option<PathBuf>,

    /// Emit JSON output
    #[arg(long)]
    json: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let cli = Cli::parse();

    if cli.list_presets {
        let presets = GlassTuner::presets();
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&presets)?);
        } else {
            for p in presets {
                println!(
                    "{:18}  blur={:4.1}px  ior={:.2}  alpha={:.2}  — {}",
                    p.id, p.blur_radius, p.refraction_ior, p.tint_alpha, p.description
                );
            }
        }
        return Ok(());
    }

    if let Some(q) = &cli.search {
        let hits = search_settings(q);
        if cli.json {
            let names: Vec<_> = hits
                .iter()
                .map(|h| serde_json::json!({
                    "page": h.entry.page.slug(),
                    "key": h.entry.key,
                    "title": h.entry.title,
                    "score": h.score
                }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&names)?);
        } else {
            for h in hits {
                println!(
                    "[{:10}] {:36} (score {}) — {}",
                    h.entry.page.slug(),
                    h.entry.title,
                    h.score,
                    h.entry.description
                );
            }
        }
        return Ok(());
    }

    let cfg_path = cli.config.unwrap_or_else(SettingsApp::default_config_path);
    let mut app = SettingsApp::new(&cfg_path);

    if cli.list_wallpapers {
        let wallpapers = app.available_wallpapers();
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&wallpapers)?);
        } else {
            for wp in wallpapers {
                let marker = if wp.active { "*" } else { " " };
                let kind_tag = if wp.is_video { "[LIVE] " } else { "       " };
                println!(
                    "{marker} {kind_tag}{:24}  {:4}x{:<4}  {}",
                    wp.label,
                    wp.width,
                    wp.height,
                    wp.path.display()
                );
            }
        }
        return Ok(());
    }

    if let Some(wp_path) = &cli.wallpaper {
        let (req, theme_req) = app.select_wallpaper_ipc_requests(wp_path)?;
        app.save()?;
        let _ = IpcClient::oneshot(
            resolve_daemon_socket_path(),
            req.clone(),
            WireFormat::Json,
            Duration::from_secs(2),
        )
        .await;
        let _ = IpcClient::oneshot(
            resolve_compositor_socket_path(),
            req,
            WireFormat::Json,
            Duration::from_secs(2),
        )
        .await;
        if let Some(theme_req) = theme_req {
            let _ = IpcClient::oneshot(
                resolve_daemon_socket_path(),
                theme_req.clone(),
                WireFormat::Json,
                Duration::from_secs(2),
            )
            .await;
            let _ = IpcClient::oneshot(
                resolve_compositor_socket_path(),
                theme_req,
                WireFormat::Json,
                Duration::from_secs(2),
            )
            .await;
        }
        if cli.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "wallpaper": wp_path,
                    "seed_hex": app.settings.appearance.seed_hex,
                    "primary": app.theme.primary,
                }))?
            );
        } else {
            println!(
                "Applied wallpaper {} (Matugen seed {} / primary {})",
                wp_path.display(),
                app.settings.appearance.seed_hex,
                app.theme.primary
            );
        }
        return Ok(());
    }

    if let Some(import_path) = &cli.import {
        let imported = FurrytiesSettings::load_from_file(import_path)
            .with_context(|| format!("failed importing settings from {}", import_path.display()))?;
        app.settings = imported;
        app.refresh_theme();
        app.save()?;
        println!("Imported and saved validated settings to {}", cfg_path.display());
        return Ok(());
    }

    if let Some(section) = &cli.reset {
        if !app.reset_section(section) {
            anyhow::bail!("unknown settings section '{section}'");
        }
        app.save()?;
        println!("Reset section '{section}' to FurrytiesOS defaults.");
        return Ok(());
    }

    if let Some(preset_id) = &cli.preset {
        let patch = app
            .apply_glass_preset(preset_id)
            .ok_or_else(|| anyhow::anyhow!("unknown Liquid Glass preset '{preset_id}'"))?;
        app.save()?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&patch)?);
        } else {
            println!(
                "Applied Liquid Glass preset '{}' (blur={:.1}px, ior={:.2}, alpha={:.2})",
                app.tuner.active_preset,
                app.settings.appearance.glass.blur_radius,
                app.settings.appearance.glass.refraction_ior,
                app.settings.appearance.glass.tint_rgba[3]
            );
        }
        return Ok(());
    }

    if let Some(dest) = &cli.export {
        let json = serde_json::to_string_pretty(&app.settings)?;
        if dest == "-" {
            println!("{json}");
        } else {
            std::fs::write(dest, json)
                .with_context(|| format!("failed exporting settings to {dest}"))?;
            println!("Exported settings to {dest}");
        }
        return Ok(());
    }

    if let Some(slug) = &cli.page {
        if let Some(p) = SettingsPage::from_slug(slug) {
            app.navigate(p);
        } else {
            anyhow::bail!("unknown settings page '{slug}'");
        }
    }

    let batch = app.render_frame(Vec2::new(1280.0, 820.0));
    println!(
        "furryties-settings ready [page={}, keymap={}({}), profile={}, {} UI commands]",
        app.ui.active_page.slug(),
        app.settings.input.keymap.layout,
        app.settings.input.keymap.variant,
        app.settings.power.active_profile,
        batch.commands.len()
    );
    Ok(())
}
