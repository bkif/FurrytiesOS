//! Command execution modules for `furryties-ctl`.

pub mod apps;
pub mod desktop;
pub mod media;
pub mod system;

use crate::cli::{Cli, Command};
use crate::format::colors::ColorConfig;
use crate::format::json::OutputMode;
use anyhow::Result;
use furryties_ipc::resolve_daemon_socket_path;
use std::path::PathBuf;
use std::time::Duration;

/// Runtime execution context shared by all `furryties-ctl` command handlers.
#[derive(Debug, Clone)]
pub struct CommandContext {
    pub socket: PathBuf,
    pub output: OutputMode,
    pub colors: ColorConfig,
    pub timeout: Duration,
}

impl CommandContext {
    pub fn from_cli(cli: &Cli) -> Self {
        Self {
            socket: cli.socket.clone().unwrap_or_else(resolve_daemon_socket_path),
            output: OutputMode::from_flags(cli.json || cli.compact, cli.compact),
            colors: ColorConfig::auto(cli.no_color),
            timeout: Duration::from_millis(cli.timeout_ms.max(250)),
        }
    }
}

/// Executes a parsed [`Cli`] command and returns formatted stdout text.
pub async fn execute(cli: Cli) -> Result<String> {
    let ctx = CommandContext::from_cli(&cli);
    match cli.command {
        Command::Status {
            detailed,
            watch,
            interval_ms,
            count,
        } => {
            if watch {
                system::cmd_status_watch(&ctx, detailed, interval_ms, count).await
            } else {
                system::cmd_status(&ctx, detailed).await
            }
        }
        Command::Mode { profile } => system::cmd_mode(&ctx, profile).await,
        Command::Info => system::cmd_info(&ctx),
        Command::Doctor => system::cmd_doctor(&ctx).await,
        Command::Completions { shell } => Ok(system::generate_completions(shell)),

        Command::Theme {
            wallpaper,
            seed,
            light,
            swatches,
        } => desktop::cmd_theme(&ctx, wallpaper, seed, light, swatches).await,
        Command::Glass {
            blur_radius,
            refraction_ior,
            chromatic_offset,
            tint_alpha,
            corner_radius,
            rim_intensity,
            noise_grain,
        } => {
            desktop::cmd_glass(
                &ctx,
                blur_radius,
                refraction_ior,
                chromatic_offset,
                tint_alpha,
                corner_radius,
                rim_intensity,
                noise_grain,
            )
            .await
        }
        Command::Wallpaper { path, action } => desktop::cmd_wallpaper(&ctx, path, action).await,
        Command::Notify {
            title,
            body,
            urgency,
            timeout_ms,
        } => desktop::cmd_notify(&ctx, title, body, urgency, timeout_ms).await,
        Command::Workspaces { action } => desktop::cmd_workspaces(&ctx, action).await,
        Command::Outputs { set_scale, scale } => desktop::cmd_outputs(&ctx, set_scale, scale).await,
        Command::Keymap {
            layout,
            variant,
            model,
            repeat_rate,
            repeat_delay_ms,
        } => desktop::cmd_keymap(&ctx, layout, variant, model, repeat_rate, repeat_delay_ms).await,

        Command::Audio { action } => media::cmd_audio(&ctx, action).await,
        Command::Brightness { percent } => media::cmd_brightness(&ctx, percent).await,
        Command::Network { action } => media::cmd_network(&ctx, action).await,
        Command::Bluetooth { action } => media::cmd_bluetooth(&ctx, action).await,

        Command::Pkg { action } => apps::cmd_pkg(&ctx, action).await,
        Command::Settings { action } => apps::cmd_settings(&ctx, action).await,
        Command::Ai { action } => apps::cmd_ai(&ctx, action).await,
    }
}
