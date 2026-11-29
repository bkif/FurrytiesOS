//! Dynamic FurrytiesOS system prompt builder injecting live [`SystemStatus`],
//! active workspace/GPU/VRAM context, RAG snippets, and sandboxed tool specifications.

use crate::context::rag::RagSnippet;
use furryties_ipc::types::SystemStatus;

/// Options controlling what live OS context is injected into the system prompt.
#[derive(Debug, Clone)]
pub struct SystemPromptConfig {
    pub include_hardware: bool,
    pub include_workspaces: bool,
    pub include_tool_schema: bool,
    pub concise_mode: bool,
}

impl Default for SystemPromptConfig {
    fn default() -> Self {
        Self {
            include_hardware: true,
            include_workspaces: true,
            include_tool_schema: true,
            concise_mode: true,
        }
    }
}

/// Builds the grounded system prompt for local Ollama models running inside FurrytiesOS.
pub fn build_system_prompt(
    status: Option<&SystemStatus>,
    rag_snippets: &[RagSnippet],
    cfg: &SystemPromptConfig,
) -> String {
    let mut prompt = String::with_capacity(2048);
    prompt.push_str(
        "You are Furryties AI, the local, privacy-first operating system assistant running natively on FurrytiesOS (Arch Linux + Wayland Liquid Glass compositor + PipeWire + Btrfs).\n",
    );
    if cfg.concise_mode {
        prompt.push_str(
            "Respond accurately, directly, and concisely. Prefer actionable Linux/Arch/Rust commands and cite retrieved workspace files when applicable.\n",
        );
    }

    if let Some(st) = status {
        if cfg.include_hardware {
            let ram_used_gib = st.metrics.memory.used_kib as f64 / (1024.0 * 1024.0);
            let ram_total_gib = st.metrics.memory.total_kib as f64 / (1024.0 * 1024.0);
            prompt.push_str(&format!(
                "\n[Live System Telemetry]\n\
                 - Performance Profile: {}\n\
                 - CPU: {:.1}% ({} MHz, governor={})\n\
                 - Memory: {:.1}/{:.1} GiB ({:.1}%)\n\
                 - GPU: {} ({}) — {:.1}% util, VRAM {}/{} MiB, {:.0}C, {:.1}W\n\
                 - Audio: sink='{}' vol={:.0}% muted={}\n\
                 - Network: connected={} ssid={}\n\
                 - Theme: seed={} dark_mode={}\n",
                st.profile,
                st.metrics.cpu.total_usage_percent,
                st.metrics.cpu.avg_freq_mhz,
                st.metrics.cpu.governor,
                ram_used_gib,
                ram_total_gib,
                st.metrics.memory.usage_percent(),
                if st.metrics.gpu.name.is_empty() {
                    "Unknown GPU"
                } else {
                    &st.metrics.gpu.name
                },
                st.metrics.gpu.driver,
                st.metrics.gpu.utilization_percent,
                st.metrics.gpu.vram_used_mib,
                st.metrics.gpu.vram_total_mib,
                st.metrics.gpu.temperature_c,
                st.metrics.gpu.power_draw_watts,
                st.audio.sink_name,
                st.audio.sink_volume * 100.0,
                st.audio.sink_muted,
                st.network.connected,
                st.network.active_ssid.as_deref().unwrap_or("ethernet/offline"),
                st.theme.seed_hex,
                st.theme.dark_mode
            ));
        }

        if cfg.include_workspaces && !st.workspaces.is_empty() {
            prompt.push_str("\n[Active Compositor Workspaces]\n");
            for ws in &st.workspaces {
                let active_tag = if ws.active { " (ACTIVE)" } else { "" };
                let titles: Vec<&str> = ws.windows.iter().take(4).map(|w| w.title.as_str()).collect();
                prompt.push_str(&format!(
                    "- WS {} '{}'{}: {} window(s) [{}]\n",
                    ws.id,
                    ws.name,
                    active_tag,
                    ws.windows.len(),
                    titles.join(", ")
                ));
            }
        }
    }

    if !rag_snippets.is_empty() {
        prompt.push_str("\n[Retrieved Workspace Context]\n");
        for (i, snip) in rag_snippets.iter().enumerate() {
            prompt.push_str(&format!(
                "--- Citation [{}] {}:L{}-L{} (score={:.2}) ---\n{}\n",
                i + 1,
                snip.path.display(),
                snip.start_line,
                snip.end_line,
                snip.score,
                snip.text
            ));
        }
    }

    if cfg.include_tool_schema {
        prompt.push_str(
            "\n[Sandboxed FurrytiesOS Tool Calls]\n\
             When the user explicitly asks to inspect or adjust the OS, emit a fenced JSON block:\n\
             ```furryties-tool\n\
             {\"tool\": \"<name>\", \"args\": { ... }}\n\
             ```\n\
             Allowed tools:\n\
             - get_status {} (read-only)\n\
             - get_workspaces {} (read-only)\n\
             - query_packages {\"pattern\": \"...\", \"updates_only\": false} (read-only)\n\
             - set_profile {\"profile\": \"gaming|dev-ai|silent\"} (requires user confirmation)\n\
             - apply_theme {\"seed_hex\": \"#RRGGBB\", \"dark_mode\": true} (requires user confirmation)\n\
             - set_volume {\"level\": 0.0..1.0, \"muted\": false} (requires user confirmation)\n\
             - set_brightness {\"level\": 0.05..1.0} (requires user confirmation)\n\
             - switch_workspace {\"id\": 1..10} (requires user confirmation)\n\
             - notify {\"title\": \"...\", \"body\": \"...\"} (requires user confirmation)\n\
             - open_file {\"path\": \"...\", \"line\": 1} (requires user confirmation)\n\
             Never emit arbitrary shell commands as tool calls.\n",
        );
    }

    prompt
}
