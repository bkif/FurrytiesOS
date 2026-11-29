//! Native FurrytiesOS app IPC bridges (`furryties-pkg`, `furryties-settings`, `furryties-ai`).

use crate::cli::{AiCommand, PkgCommand, SettingsCommand};
use crate::commands::CommandContext;
use crate::format::json::{format_json, OutputMode};
use crate::format::table::{render_grid_table, render_kv_table};
use anyhow::{Context, Result};
use furryties_ipc::app_types::{AiPromptRequest, PackageQuery, SettingValue, SettingsPatch};
use furryties_ipc::client::IpcClient;
use furryties_ipc::protocol::{Request, Response, WireFormat};

pub async fn cmd_pkg(ctx: &CommandContext, action: PkgCommand) -> Result<String> {
    match action {
        PkgCommand::Query {
            pattern,
            installed,
            updates,
            aur,
            limit,
        } => {
            let query = PackageQuery {
                pattern,
                installed_only: installed,
                updates_only: updates,
                orphans_only: false,
                include_aur: aur,
                limit,
            };
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::QueryPackages(query),
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to query packages")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            if let Response::Packages(pkgs) = resp {
                let rows: Vec<Vec<String>> = pkgs
                    .iter()
                    .map(|p| {
                        vec![
                            p.name.clone(),
                            p.version.clone(),
                            p.available_version.clone().unwrap_or_else(|| "—".into()),
                            format!("{:?}", p.source),
                            if p.installed { "installed" } else { "available" }.into(),
                        ]
                    })
                    .collect();
                return Ok(render_grid_table(
                    &["Package", "Version", "Update", "Source", "State"],
                    &rows,
                ));
            }
            Ok("No package results returned.\n".into())
        }
        PkgCommand::Plan {
            packages,
            remove,
            snapshot,
        } => {
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::PlanPackageTransaction {
                    packages,
                    remove,
                    create_snapshot: snapshot,
                },
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to plan package transaction")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            if let Response::PackageTransaction(tx) = resp {
                return Ok(render_kv_table(
                    "Package Transaction Plan",
                    &[
                        ("Transaction", tx.transaction_id.to_string()),
                        ("Action", format!("{:?}", tx.action)),
                        ("Packages", tx.packages.join(", ")),
                        (
                            "Btrfs Snapshot",
                            tx.snapshot_name.unwrap_or_else(|| "disabled".into()),
                        ),
                        (
                            "Download Size",
                            format!("{:.2} MiB", tx.download_bytes as f64 / 1_048_576.0),
                        ),
                        ("Dry Run", tx.dry_run.to_string()),
                        ("Status", tx.message),
                    ],
                ));
            }
            Ok("Transaction plan generated.\n".into())
        }
    }
}

pub async fn cmd_settings(ctx: &CommandContext, action: SettingsCommand) -> Result<String> {
    match action {
        SettingsCommand::Get => {
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::GetSettings,
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to query settings")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            if let Response::Settings(snap) = resp {
                return Ok(render_kv_table(
                    "FurrytiesOS Active Settings",
                    &[
                        ("Schema Version", snap.schema_version.to_string()),
                        ("Profile", snap.profile.to_string()),
                        (
                            "Keymap",
                            format!("{}({})", snap.keymap.layout, snap.keymap.variant),
                        ),
                        ("Dark Mode", snap.dark_mode.to_string()),
                        ("Theme Seed", ctx.colors.swatch(&snap.seed_hex)),
                        ("Sections", snap.sections.len().to_string()),
                    ],
                ));
            }
            Ok("Settings snapshot unavailable.\n".into())
        }
        SettingsCommand::Set {
            section,
            key,
            value,
            persist,
        } => {
            let parsed_val = parse_setting_value(&value);
            let patch = SettingsPatch::new(&section, persist).with_value(&key, parsed_val);
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::ApplySettings(patch),
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to apply settings patch")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            Ok(format!("Updated {section}.{key} = {value} (persist={persist}).\n"))
        }
    }
}

/// Infers typed [`SettingValue`] from CLI string input (bool -> int -> float -> text).
pub fn parse_setting_value(raw: &str) -> SettingValue {
    if raw.eq_ignore_ascii_case("true") {
        return SettingValue::Bool(true);
    }
    if raw.eq_ignore_ascii_case("false") {
        return SettingValue::Bool(false);
    }
    if let Ok(i) = raw.parse::<i64>() {
        return SettingValue::Int(i);
    }
    if let Ok(f) = raw.parse::<f64>() {
        return SettingValue::Float(f);
    }
    SettingValue::Text(raw.to_string())
}

pub async fn cmd_ai(ctx: &CommandContext, action: AiCommand) -> Result<String> {
    match action {
        AiCommand::Models => {
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::AiListModels,
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to query local AI models")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            if let Response::AiModels(models) = resp {
                let rows: Vec<Vec<String>> = models
                    .iter()
                    .map(|m| {
                        vec![
                            m.name.clone(),
                            m.family.clone(),
                            m.parameter_size.clone(),
                            m.quantization.clone(),
                            format!("{:.2} GiB", m.size_bytes as f64 / 1_073_741_824.0),
                        ]
                    })
                    .collect();
                return Ok(render_grid_table(
                    &["Model", "Family", "Params", "Quant", "Size"],
                    &rows,
                ));
            }
            Ok("No AI models returned.\n".into())
        }
        AiCommand::Ask {
            prompt,
            model,
            tools,
        } => {
            let mut req = AiPromptRequest::simple(model, prompt);
            req.allow_tool_calls = tools;
            let resp = IpcClient::oneshot(
                &ctx.socket,
                Request::AiPrompt(req),
                WireFormat::Json,
                ctx.timeout,
            )
            .await
            .context("failed to dispatch AI prompt")?;
            if ctx.output.is_json() {
                return format_json(&resp, ctx.output == OutputMode::JsonCompact);
            }
            if let Response::AiAccepted { session_id } = resp {
                return Ok(format!(
                    "Prompt accepted by furryties-ai (session={session_id}).\n"
                ));
            }
            Ok("AI prompt submitted.\n".into())
        }
    }
}
