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
                // Offline preview fallback directly via furryties-theme
                if let Some(wp) = wallpaper {
                    furryties_theme::theme_from_wallpaper(&wp, !light)?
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
            IpcClient::oneshot(
                &ctx.socket,
                Request::SetWallpaper(path.clone()),
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to set wallpaper")?;

            if using_default_socket && compositor_sock != ctx.socket {
                let _ = IpcClient::oneshot(
                    &compositor_sock,
                    Request::SetWallpaper(path.clone()),
                    WireFormat::Json,
                    ctx.timeout,
                )
                .await;
            }

            if ctx.output.is_json() {
                return format_json(
                    &serde_json::json!({
                        "action": "set",
                        "path": path,
                        "kind": kind,
                    }),
                    ctx.output == OutputMode::JsonCompact,
                );
            }
            Ok(format!("Wallpaper ({kind}) updated to {}\n", path.display()))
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
