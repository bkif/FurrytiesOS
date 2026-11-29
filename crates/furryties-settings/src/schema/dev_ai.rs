//! Developer toolchain and Local AI (Ollama, CUDA/ROCm, Containers, Rust sccache/mold) schema.

use furryties_ipc::app_types::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Complete Developer & Local AI settings section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevAiSettings {
    pub ollama_enabled: bool,
    pub ollama_host: String,
    pub ollama_port: u16,
    pub default_ai_model: String,
    pub ai_context_tokens: u32,
    pub ai_gpu_offload_pct: u8,
    pub ai_require_tool_confirmation: bool,
    pub container_runtime: String,
    pub rust_use_mold_linker: bool,
    pub rust_sccache_enabled: bool,
    pub ssh_agent_autostart: bool,
}

impl Default for DevAiSettings {
    fn default() -> Self {
        Self {
            ollama_enabled: true,
            ollama_host: "127.0.0.1".to_string(),
            ollama_port: 11434,
            default_ai_model: "qwen2.5-coder:7b".to_string(),
            ai_context_tokens: 8192,
            ai_gpu_offload_pct: 100,
            ai_require_tool_confirmation: true,
            container_runtime: "podman".to_string(),
            rust_use_mold_linker: true,
            rust_sccache_enabled: true,
            ssh_agent_autostart: true,
        }
    }
}

impl DevAiSettings {
    pub fn sanitize(&mut self) {
        if self.ollama_host.trim().is_empty() {
            self.ollama_host = "127.0.0.1".to_string();
        }
        if self.ollama_port == 0 {
            self.ollama_port = 11434;
        }
        if self.default_ai_model.trim().is_empty() {
            self.default_ai_model = "qwen2.5-coder:7b".to_string();
        }
        self.ai_context_tokens = self.ai_context_tokens.clamp(1024, 131_072);
        self.ai_gpu_offload_pct = self.ai_gpu_offload_pct.min(100);
        if !matches!(self.container_runtime.as_str(), "podman" | "docker" | "none") {
            self.container_runtime = "podman".to_string();
        }
    }

    pub fn ollama_endpoint(&self) -> String {
        format!("http://{}:{}", self.ollama_host, self.ollama_port)
    }

    pub fn to_ipc_map(&self) -> BTreeMap<String, SettingValue> {
        let mut m = BTreeMap::new();
        m.insert(
            "ollama_enabled".into(),
            SettingValue::Bool(self.ollama_enabled),
        );
        m.insert("ollama_host".into(), SettingValue::Text(self.ollama_host.clone()));
        m.insert("ollama_port".into(), SettingValue::Int(self.ollama_port as i64));
        m.insert(
            "default_ai_model".into(),
            SettingValue::Text(self.default_ai_model.clone()),
        );
        m.insert(
            "ai_context_tokens".into(),
            SettingValue::Int(self.ai_context_tokens as i64),
        );
        m.insert(
            "ai_gpu_offload_pct".into(),
            SettingValue::Int(self.ai_gpu_offload_pct as i64),
        );
        m.insert(
            "ai_require_tool_confirmation".into(),
            SettingValue::Bool(self.ai_require_tool_confirmation),
        );
        m.insert(
            "container_runtime".into(),
            SettingValue::Text(self.container_runtime.clone()),
        );
        m.insert(
            "rust_use_mold_linker".into(),
            SettingValue::Bool(self.rust_use_mold_linker),
        );
        m.insert(
            "rust_sccache_enabled".into(),
            SettingValue::Bool(self.rust_sccache_enabled),
        );
        m
    }

    pub fn apply_ipc_map(&mut self, values: &BTreeMap<String, SettingValue>) {
        for (k, v) in values {
            match (k.as_str(), v) {
                ("ollama_enabled", SettingValue::Bool(b)) => self.ollama_enabled = *b,
                ("ollama_host", SettingValue::Text(s)) => self.ollama_host = s.clone(),
                ("ollama_port", SettingValue::Int(n)) => {
                    self.ollama_port = (*n).clamp(1, 65535) as u16;
                }
                ("default_ai_model", SettingValue::Text(s)) => self.default_ai_model = s.clone(),
                ("ai_context_tokens", SettingValue::Int(n)) => {
                    self.ai_context_tokens = (*n).clamp(1024, 131_072) as u32;
                }
                ("ai_gpu_offload_pct", SettingValue::Int(n)) => {
                    self.ai_gpu_offload_pct = (*n).clamp(0, 100) as u8;
                }
                ("ai_require_tool_confirmation", SettingValue::Bool(b)) => {
                    self.ai_require_tool_confirmation = *b;
                }
                ("container_runtime", SettingValue::Text(s)) => {
                    self.container_runtime = s.clone();
                }
                ("rust_use_mold_linker", SettingValue::Bool(b)) => self.rust_use_mold_linker = *b,
                ("rust_sccache_enabled", SettingValue::Bool(b)) => self.rust_sccache_enabled = *b,
                _ => {}
            }
        }
        self.sanitize();
    }
}
