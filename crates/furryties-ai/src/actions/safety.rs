//! Sandboxed tool allowlist, risk classifier (`SafeReadOnly`, `ConfirmRequired`, `Denied`),
//! and argument validator preventing arbitrary shell execution or path traversal.

use crate::actions::parser::ParsedToolCall;
use furryties_ipc::app_types::{CodeOpenRequest, PackageQuery};
use furryties_ipc::protocol::{CompositorAction, Request};
use furryties_ipc::types::{AudioTarget, NotificationPayload, PerformanceProfile};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Security risk tier assigned to every parsed tool invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolRiskLevel {
    /// Read-only inspection that cannot mutate OS state (may auto-run).
    SafeReadOnly,
    /// Mutates desktop/OS state; requires explicit user confirmation before dispatch.
    ConfirmRequired,
    /// Explicitly forbidden (arbitrary shell, destructive commands, unknown tools, bad args).
    Denied,
}

/// Classification and validated IPC translation for a single tool invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSafetyVerdict {
    pub tool: String,
    pub risk: ToolRiskLevel,
    pub summary: String,
    pub rationale: String,
    pub ipc_request: Option<Request>,
}

/// Classifies `call` against the strict FurrytiesOS allowlist and validates all arguments.
pub fn classify_and_validate(call: &ParsedToolCall) -> ToolSafetyVerdict {
    let tool = call.tool.trim().to_ascii_lowercase();

    // Explicitly block any shell/exec/sudo/delete attempt with a clear audit rationale
    if matches!(
        tool.as_str(),
        "shell" | "bash" | "sh" | "exec" | "run_command" | "sudo" | "rm" | "delete_file" | "eval"
    ) {
        return ToolSafetyVerdict {
            tool,
            risk: ToolRiskLevel::Denied,
            summary: "Blocked arbitrary command execution".into(),
            rationale: "Furryties AI sandbox forbids arbitrary shell or destructive filesystem tools.".into(),
            ipc_request: None,
        };
    }

    match tool.as_str() {
        "get_status" => ToolSafetyVerdict {
            tool,
            risk: ToolRiskLevel::SafeReadOnly,
            summary: "Read live FurrytiesOS hardware & session status".into(),
            rationale: "Read-only telemetry query via furrytiesd.".into(),
            ipc_request: Some(Request::GetStatus),
        },
        "get_workspaces" => ToolSafetyVerdict {
            tool,
            risk: ToolRiskLevel::SafeReadOnly,
            summary: "List active compositor workspaces and windows".into(),
            rationale: "Read-only compositor state query.".into(),
            ipc_request: Some(Request::GetWorkspaces),
        },
        "query_packages" => {
            let pattern = call
                .args
                .get("pattern")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .chars()
                .take(80)
                .collect::<String>();
            let updates_only = call
                .args
                .get("updates_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let installed_only = call
                .args
                .get("installed_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let orphans_only = call
                .args
                .get("orphans_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::SafeReadOnly,
                summary: format!("Query ALPM packages (pattern='{pattern}', updates_only={updates_only})"),
                rationale: "Read-only ALPM database lookup.".into(),
                ipc_request: Some(Request::QueryPackages(PackageQuery {
                    pattern,
                    installed_only,
                    updates_only,
                    orphans_only,
                    include_aur: false,
                    limit: 25,
                })),
            }
        }
        "set_profile" => {
            let Some(raw) = call.args.get("profile").and_then(|v| v.as_str()) else {
                return denied(&tool, "Missing required string argument 'profile'");
            };
            let Ok(profile) = raw.parse::<PerformanceProfile>() else {
                return denied(&tool, &format!("Invalid performance profile '{raw}'"));
            };
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Switch system performance profile to '{profile}'"),
                rationale: "Modifies CPU governor, thermal/fan curve, and GPU power target.".into(),
                ipc_request: Some(Request::SetProfile(profile)),
            }
        }
        "apply_theme" => {
            let seed_hex = call
                .args
                .get("seed_hex")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string());
            if let Some(ref hex) = seed_hex {
                if !(hex.len() == 7
                    && hex.starts_with('#')
                    && hex[1..].bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return denied(&tool, &format!("Invalid hex color '{hex}'"));
                }
            }
            let dark_mode = call
                .args
                .get("dark_mode")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!(
                    "Apply Matugen theme (seed={}, dark_mode={})",
                    seed_hex.as_deref().unwrap_or("wallpaper"),
                    dark_mode
                ),
                rationale: "Re-generates desktop Liquid Glass theme tokens.".into(),
                ipc_request: Some(Request::ApplyTheme {
                    wallpaper: None,
                    seed_hex,
                    dark_mode,
                }),
            }
        }
        "set_volume" => {
            let Some(level_f64) = call.args.get("level").and_then(|v| v.as_f64()) else {
                return denied(&tool, "Missing numeric argument 'level' (0.0..=1.0)");
            };
            let level = (level_f64 as f32).clamp(0.0, 1.0);
            let muted = call
                .args
                .get("muted")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Set PipeWire audio volume to {:.0}% (muted={muted})", level * 100.0),
                rationale: "Modifies active PipeWire default audio sink.".into(),
                ipc_request: Some(Request::SetVolume {
                    target: AudioTarget::DefaultSink,
                    level,
                    muted,
                }),
            }
        }
        "set_brightness" => {
            let Some(level_f64) = call.args.get("level").and_then(|v| v.as_f64()) else {
                return denied(&tool, "Missing numeric argument 'level' (0.05..=1.0)");
            };
            let level = (level_f64 as f32).clamp(0.05, 1.0);
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Set display backlight brightness to {:.0}%", level * 100.0),
                rationale: "Adjusts hardware display backlight.".into(),
                ipc_request: Some(Request::SetBrightness { level }),
            }
        }
        "switch_workspace" => {
            let Some(id_u64) = call.args.get("id").and_then(|v| v.as_u64()) else {
                return denied(&tool, "Missing integer workspace argument 'id' (1..=10)");
            };
            if !(1..=10).contains(&id_u64) {
                return denied(&tool, "Workspace 'id' must be in range 1..=10");
            }
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Switch compositor to workspace {id_u64}"),
                rationale: "Changes active Wayland compositor workspace.".into(),
                ipc_request: Some(Request::CompositorCommand(
                    CompositorAction::SwitchWorkspace { id: id_u64 as u8 },
                )),
            }
        }
        "notify" => {
            let title = call
                .args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Furryties AI")
                .trim()
                .chars()
                .take(120)
                .collect::<String>();
            let body = call
                .args
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .chars()
                .take(300)
                .collect::<String>();
            if body.is_empty() {
                return denied(&tool, "Notification 'body' cannot be empty");
            }
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Send desktop notification '{title}'"),
                rationale: "Displays a desktop notification via furryties-shell.".into(),
                ipc_request: Some(Request::PushNotification(NotificationPayload::new(
                    "furryties-ai", title, body,
                ))),
            }
        }
        "open_file" => {
            let Some(path_str) = call.args.get("path").and_then(|v| v.as_str()) else {
                return denied(&tool, "Missing string argument 'path'");
            };
            let trimmed = path_str.trim();
            if trimmed.is_empty()
                || trimmed.contains("..")
                || trimmed.starts_with("/etc/shadow")
                || trimmed.starts_with("/root/")
            {
                return denied(
                    &tool,
                    "Rejected path containing traversal ('..') or restricted system secret path",
                );
            }
            let line = call
                .args
                .get("line")
                .and_then(|v| v.as_u64())
                .map(|n| n.min(u32::MAX as u64) as u32);
            ToolSafetyVerdict {
                tool,
                risk: ToolRiskLevel::ConfirmRequired,
                summary: format!("Open '{}' in furryties-code", trimmed),
                rationale: "Opens a file in furryties-code editor.".into(),
                ipc_request: Some(Request::CodeOpenFile(CodeOpenRequest {
                    path: PathBuf::from(trimmed),
                    line,
                    column: None,
                    focus_window: true,
                })),
            }
        }
        other => denied(
            other,
            &format!("Tool '{other}' is not on the Furryties AI allowlist"),
        ),
    }
}

fn denied(tool: &str, reason: &str) -> ToolSafetyVerdict {
    ToolSafetyVerdict {
        tool: tool.to_string(),
        risk: ToolRiskLevel::Denied,
        summary: format!("Denied tool '{tool}'"),
        rationale: reason.to_string(),
        ipc_request: None,
    }
}
