//! Desktop theming, Liquid Glass uniforms, wallpaper, notifications,
//! workspaces, outputs, and XKB keymap commands for `furryties-ctl`.

use crate::cli::{NotifyUrgencyArg, WallpaperCommand, WorkspaceCommand};
use crate::commands::CommandContext;
use crate::format::json::{format_json, OutputMode};
use crate::format::table::{render_grid_table, render_kv_table};
use anyhow::{Context, Result};
use furryties_ipc::app_types::{GlassParamsUpdate, KeymapSpec};
use furryties_ipc::client::IpcClient;
use furryties_ipc::protocol::{CompositorAction, Request, Response, WireFormat};
use furryties_ipc::types::{NotificationPayload, NotificationUrgency, ThemeTokens};
use std::path::PathBuf;

pub async fn cmd_theme(
    ctx: &CommandContext,
    wallpaper: Option<PathBuf>,
    seed: Option<String>,
    light: bool,
    swatches: bool,
) -> Result<String> {
    let req = Request::ApplyTheme {
        wallpaper: wallpaper.clone(),
        seed_hex: seed.clone(),
        dark_mode: !light,
    };
    let tokens: ThemeTokens =
        match IpcClient::oneshot(&ctx.socket, req, WireFormat::Json, ctx.timeout).await {
            Ok(Response::Theme(t)) => *t,
            Ok(_) => ThemeTokens::default(),
            Err(_) => {
                // Offline preview fallback directly via furryties-theme (honoring built-in HCT presets)
                if let Some(wp) = wallpaper {
                    furryties_theme::theme_from_wallpaper_with_preset(&wp, !light)?
                } else {
                    furryties_theme::theme_from_hex(seed.as_deref().unwrap_or("#6750A4"), !light)?
                }
            }
        };

    if ctx.output.is_json() {
        return format_json(&tokens, ctx.output == OutputMode::JsonCompact);
    }

    if swatches {
        let rows = vec![
            ("Seed", ctx.colors.swatch(&tokens.seed_hex)),
            ("Primary", ctx.colors.swatch(&tokens.primary)),
            ("On Primary", ctx.colors.swatch(&tokens.on_primary)),
            ("Primary Container", ctx.colors.swatch(&tokens.primary_container)),
            ("Secondary", ctx.colors.swatch(&tokens.secondary)),
            ("Tertiary", ctx.colors.swatch(&tokens.tertiary)),
            ("Surface", ctx.colors.swatch(&tokens.surface)),
            ("Surface Container", ctx.colors.swatch(&tokens.surface_container)),
            ("On Surface", ctx.colors.swatch(&tokens.on_surface)),
            ("Outline", ctx.colors.swatch(&tokens.outline)),
            ("Error", ctx.colors.swatch(&tokens.error)),
        ];
        Ok(render_kv_table("FurrytiesOS Matugen HCT Palette", &rows))
    } else {
        Ok(format!(
            "Applied theme seed={} primary={} surface={} ({})\n",
            ctx.colors.swatch(&tokens.seed_hex),
            ctx.colors.swatch(&tokens.primary),
            ctx.colors.swatch(&tokens.surface),
            if tokens.dark_mode { "dark" } else { "light" }
        ))
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn cmd_glass(
    ctx: &CommandContext,
    blur_radius: Option<f32>,
    refraction_ior: Option<f32>,
    chromatic_offset: Option<f32>,
    tint_alpha: Option<f32>,
    corner_radius: Option<f32>,
    rim_intensity: Option<f32>,
    noise_grain: Option<f32>,
) -> Result<String> {
    let patch = GlassParamsUpdate {
        blur_radius,
        refraction_ior,
        chromatic_offset,
        tint_alpha,
        corner_radius,
        rim_intensity,
        noise_grain,
    };
    let resp = IpcClient::oneshot(
        &ctx.socket,
        Request::SetGlassParams(patch),
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to update Liquid Glass parameters")?;

    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    match resp {
        Response::GlassParams(u) => Ok(render_kv_table(
            "Liquid Glass Shader Uniforms",
            &[
                ("Blur Radius", format!("{:.1} px", u.blur_radius)),
                ("Refraction IOR", format!("{:.3}", u.refraction_ior)),
                ("Chromatic Offset", format!("{:.4}", u.chromatic_offset)),
                ("Tint Alpha", format!("{:.2}", u.tint_rgba[3])),
                ("Corner Radius", format!("{:.1} px", u.corner_radius)),
                ("Specular Rim", format!("{:.2}", u.specular_rim_rgba[3])),
            ],
        )),
        _ => Ok("Updated Liquid Glass shader uniforms.\n".into()),
    }
}

/// Updates or creates a `theme.toml` file with the requested wallpaper path and optional preset seed.
fn persist_wallpaper_to_theme_toml(wallpaper_path: &std::path::Path) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    if let Some(cfg_home) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    {
        targets.push(cfg_home.join("furryties").join("theme.toml"));
    }
    if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        if !sudo_user.is_empty() && sudo_user != "root" {
            let p = PathBuf::from("/home")
                .join(sudo_user)
                .join(".config/furryties/theme.toml");
            if p.parent().map(|d| d.exists()).unwrap_or(false) && !targets.contains(&p) {
                targets.push(p);
            }
        }
    }
    let live_user_cfg = PathBuf::from("/home/furryties/.config/furryties/theme.toml");
    if live_user_cfg.parent().map(|d| d.exists()).unwrap_or(false)
        && !targets.contains(&live_user_cfg)
    {
        targets.push(live_user_cfg);
    }

    let is_video = furryties_theme::is_video_wallpaper_ext(wallpaper_path);
    let preset_seed = furryties_theme::preset_seed_for_wallpaper(wallpaper_path);
    let wp_escaped = wallpaper_path.display().to_string().replace('"', "\\\"");
    let mode = if is_video { "video" } else { "image" };

    let mut written = Vec::new();
    for target in targets {
        if let Some(parent) = target.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                continue;
            }
        }
        let existing = std::fs::read_to_string(&target).unwrap_or_default();
        let mut out_lines = Vec::new();
        let mut saw_wallpaper = false;
        let mut saw_mode = false;
        let mut saw_seed = false;

        for line in existing.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("wallpaper ") || trimmed.starts_with("wallpaper=") {
                out_lines.push(format!("wallpaper = \"{wp_escaped}\""));
                saw_wallpaper = true;
            } else if trimmed.starts_with("wallpaper_mode ") || trimmed.starts_with("wallpaper_mode=")
            {
                out_lines.push(format!("wallpaper_mode = \"{mode}\""));
                saw_mode = true;
            } else if (trimmed.starts_with("seed_hex ") || trimmed.starts_with("seed_hex="))
                && preset_seed.is_some()
            {
                out_lines.push(format!("seed_hex = \"{}\"", preset_seed.unwrap()));
                saw_seed = true;
            } else {
                out_lines.push(line.to_string());
            }
        }
        if !saw_wallpaper {
            out_lines.push(format!("wallpaper = \"{wp_escaped}\""));
        }
        if !saw_mode {
            out_lines.push(format!("wallpaper_mode = \"{mode}\""));
        }
        if !saw_seed {
            if let Some(seed) = preset_seed {
                out_lines.push(format!("seed_hex = \"{seed}\""));
            }
        }
        let mut content = out_lines.join("\n");
        content.push('\n');
        if std::fs::write(&target, content).is_ok() {
            written.push(target);
        }
    }
    written
}

pub async fn cmd_wallpaper(
    ctx: &CommandContext,
    path: Option<PathBuf>,
    action: Option<WallpaperCommand>,
) -> Result<String> {
    let compositor_sock = furryties_ipc::resolve_compositor_socket_path();
    let using_default_socket = ctx.socket == furryties_ipc::resolve_daemon_socket_path();

    let resolved = match (action, path) {
        (Some(act), _) => act,
        (None, Some(p)) => WallpaperCommand::Set { path: p },
        (None, None) => {
            anyhow::bail!("missing wallpaper path or subcommand (`set <path>`, `pause`, `resume`)");
        }
    };

    match resolved {
        WallpaperCommand::Set { path } => {
            let kind = if furryties_theme::is_video_wallpaper_ext(&path) {
                "live video"
            } else {
                "static image"
            };

            let mut daemon_delivered = false;
            let mut compositor_delivered = false;
            let mut last_err: Option<anyhow::Error> = None;

            if using_default_socket {
                for sock in furryties_ipc::daemon_socket_candidates() {
                    if !sock.exists() {
                        continue;
                    }
                    match IpcClient::oneshot(
                        &sock,
                        Request::SetWallpaper(path.clone()),
                        WireFormat::Json,
                        ctx.timeout,
                    )
                    .await
                    {
                        Ok(_) => {
                            daemon_delivered = true;
                            break;
                        }
                        Err(e) => last_err = Some(e.into()),
                    }
                }
                for sock in furryties_ipc::compositor_socket_candidates() {
                    if !sock.exists() {
                        continue;
                    }
                    match IpcClient::oneshot(
                        &sock,
                        Request::SetWallpaper(path.clone()),
                        WireFormat::Json,
                        ctx.timeout,
                    )
                    .await
                    {
                        Ok(_) => {
                            compositor_delivered = true;
                            break;
                        }
                        Err(e) => last_err = Some(e.into()),
                    }
                }
            } else {
                match IpcClient::oneshot(
                    &ctx.socket,
                    Request::SetWallpaper(path.clone()),
                    WireFormat::Json,
                    ctx.timeout,
                )
                .await
                {
                    Ok(_) => daemon_delivered = true,
                    Err(e) => last_err = Some(e.into()),
                }
            }

            let live_applied = daemon_delivered || compositor_delivered;
            let persisted_paths = if using_default_socket || !live_applied {
                persist_wallpaper_to_theme_toml(&path)
            } else {
                Vec::new()
            };

            if !live_applied && persisted_paths.is_empty() {
                if let Some(err) = last_err {
                    return Err(err).context("failed to set wallpaper via IPC or persist theme.toml");
                }
                anyhow::bail!(
                    "no running furrytiesd/furryties-compositor IPC socket found and could not write theme.toml"
                );
            }

            if ctx.output.is_json() {
                return format_json(
                    &serde_json::json!({
                        "action": "set",
                        "path": path,
                        "kind": kind,
                        "live_applied": live_applied,
                        "persisted": !persisted_paths.is_empty(),
                    }),
                    ctx.output == OutputMode::JsonCompact,
                );
            }
            if live_applied {
                Ok(format!("Wallpaper ({kind}) updated to {}\n", path.display()))
            } else {
                Ok(format!(
                    "Wallpaper ({kind}) saved to theme.toml ({}) — will apply when compositor starts.\n",
                    path.display()
                ))
            }
        }
        WallpaperCommand::Pause => {
            let req = Request::CompositorCommand(CompositorAction::PauseWallpaper);
            let target = if using_default_socket && compositor_sock.exists() {
                &compositor_sock
            } else {
                &ctx.socket
            };
            let resp = IpcClient::oneshot(target, req, WireFormat::Json, ctx.timeout)
                .await
                .context("failed to pause live video wallpaper")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            Ok("Live video wallpaper paused.\n".into())
        }
        WallpaperCommand::Resume => {
            let req = Request::CompositorCommand(CompositorAction::ResumeWallpaper);
            let target = if using_default_socket && compositor_sock.exists() {
                &compositor_sock
            } else {
                &ctx.socket
            };
            let resp = IpcClient::oneshot(target, req, WireFormat::Json, ctx.timeout)
                .await
                .context("failed to resume live video wallpaper")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            Ok("Live video wallpaper resumed.\n".into())
        }
    }
}

pub async fn cmd_notify(
    ctx: &CommandContext,
    title: String,
    body: String,
    urgency: NotifyUrgencyArg,
    timeout_ms: u32,
) -> Result<String> {
    let mut payload = NotificationPayload::new("furryties-ctl", title, body);
    payload.urgency = match urgency {
        NotifyUrgencyArg::Low => NotificationUrgency::Low,
        NotifyUrgencyArg::Normal => NotificationUrgency::Normal,
        NotifyUrgencyArg::Critical => NotificationUrgency::Critical,
    };
    payload.timeout_ms = timeout_ms;
    IpcClient::oneshot(
        &ctx.socket,
        Request::PushNotification(payload.clone()),
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to push notification")?;

    if ctx.output.is_json() {
        return format_json(&payload, ctx.output == OutputMode::JsonCompact);
    }
    Ok(format!("Notification dispatched (id={}).\n", payload.id))
}

pub async fn cmd_workspaces(
    ctx: &CommandContext,
    action: Option<WorkspaceCommand>,
) -> Result<String> {
    let compositor_sock = furryties_ipc::resolve_compositor_socket_path();
    let using_default_socket = ctx.socket == furryties_ipc::resolve_daemon_socket_path();
    let target = if using_default_socket && compositor_sock.exists() {
        &compositor_sock
    } else {
        &ctx.socket
    };

    match action.unwrap_or(WorkspaceCommand::List) {
        WorkspaceCommand::List => {
            let resp = IpcClient::oneshot(
                target,
                Request::GetWorkspaces,
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to query workspaces")?;
            let Response::Workspaces(list) = resp else {
                anyhow::bail!("unexpected response for GetWorkspaces: {resp:?}");
            };
            if ctx.output.is_json() {
                return format_json(&list, ctx.output == OutputMode::JsonCompact);
            }
            let rows: Vec<Vec<String>> = list
                .iter()
                .map(|ws| {
                    vec![
                        if ws.active {
                            format!("* {}", ws.id)
                        } else {
                            format!("  {}", ws.id)
                        },
                        ws.name.clone(),
                        ws.layout.clone(),
                        ws.windows.len().to_string(),
                    ]
                })
                .collect();
            Ok(render_grid_table(
                &["ID", "Name", "Layout", "Windows"],
                &rows,
            ))
        }
        other => {
            let act = match other {
                WorkspaceCommand::Switch { id } => CompositorAction::SwitchWorkspace { id },
                WorkspaceCommand::MoveTo { id } => CompositorAction::MoveWindowToWorkspace {
                    window_id: None,
                    workspace_id: id,
                },
                WorkspaceCommand::CycleLayout => CompositorAction::CycleLayout,
                WorkspaceCommand::Fullscreen => CompositorAction::ToggleFullscreen,
                WorkspaceCommand::Float => CompositorAction::ToggleFloating,
                WorkspaceCommand::Overview => CompositorAction::ToggleOverview,
                WorkspaceCommand::Lock => CompositorAction::LockSession,
                WorkspaceCommand::List => unreachable!(),
            };
            let resp = IpcClient::oneshot(
                target,
                Request::CompositorCommand(act.clone()),
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to dispatch compositor command")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            Ok(format!("Dispatched compositor action: {act:?}\n"))
        }
    }
}

pub async fn cmd_outputs(
    ctx: &CommandContext,
    set_scale: Option<String>,
    scale: Option<f32>,
) -> Result<String> {
    let compositor_sock = furryties_ipc::resolve_compositor_socket_path();
    let using_default_socket = ctx.socket == furryties_ipc::resolve_daemon_socket_path();
    let target = if using_default_socket && compositor_sock.exists() {
        &compositor_sock
    } else {
        &ctx.socket
    };

    if let Some(output) = set_scale {
        let factor = scale.unwrap_or(1.0).clamp(0.5, 4.0);
        let scale_millis = (factor * 1000.0).round() as u32;
        let resp = IpcClient::oneshot(
            target,
            Request::CompositorCommand(CompositorAction::SetOutputScale {
                output: output.clone(),
                scale_millis,
            }),
            WireFormat::Json,
            ctx.timeout,
        )
        .await
        .context("failed to update output scale")?;
        if ctx.output.is_json() {
            return format_json(&resp, ctx.output == OutputMode::JsonCompact);
        }
        return Ok(format!("Updated output '{output}' scale to {factor:.2}x.\n"));
    }

    let resp = IpcClient::oneshot(
        target,
        Request::GetOutputs,
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to query outputs")?;
    let Response::Outputs(outputs) = resp else {
        anyhow::bail!("unexpected response for GetOutputs: {resp:?}");
    };
    if ctx.output.is_json() {
        return format_json(&outputs, ctx.output == OutputMode::JsonCompact);
    }
    let rows: Vec<Vec<String>> = outputs
        .iter()
        .map(|o| {
            vec![
                o.name.clone(),
                format!("{}x{}", o.width, o.height),
                format!("{:.1} Hz", o.refresh_hz),
                format!("{:.2}x", o.scale),
                if o.focused { "Focused" } else { "Active" }.into(),
            ]
        })
        .collect();
    Ok(render_grid_table(
        &["Output", "Resolution", "Refresh", "Scale", "State"],
        &rows,
    ))
}

pub async fn cmd_keymap(
    ctx: &CommandContext,
    layout: String,
    variant: String,
    model: String,
    repeat_rate: u16,
    repeat_delay_ms: u16,
) -> Result<String> {
    let spec = KeymapSpec {
        layout,
        variant,
        model,
        options: vec!["caps:escape".into()],
        repeat_rate,
        repeat_delay_ms,
    };
    let resp = IpcClient::oneshot(
        &ctx.socket,
        Request::SetKeymap(spec.clone()),
        WireFormat::Json,
        ctx.timeout,
    )
    .await
    .context("failed to update keymap")?;
    if ctx.output.is_json() {
        return format_json(&resp, ctx.output == OutputMode::JsonCompact);
    }
    Ok(format!(
        "Applied XKB keymap {}({}) model={} repeat={}/{}ms.\n",
        spec.layout, spec.variant, spec.model, spec.repeat_rate, spec.repeat_delay_ms
    ))
}
