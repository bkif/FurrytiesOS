//! Ollama local HTTP REST API data structures and conversions to `furryties-ipc`.

use furryties_ipc::app_types::{AiMessage, AiModelInfo, AiRole};
use serde::{Deserialize, Serialize};

/// Model detail sub-object returned by `GET /api/tags` and `POST /api/show`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OllamaModelDetails {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub parameter_size: String,
    #[serde(default)]
    pub quantization_level: String,
}

/// Single model entry from `GET /api/tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OllamaTagEntry {
    pub name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub modified_at: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: String,
    #[serde(default)]
    pub details: OllamaModelDetails,
}

impl OllamaTagEntry {
    pub fn to_ipc_model_info(&self) -> AiModelInfo {
        AiModelInfo {
            name: self.name.clone(),
            size_bytes: self.size,
            parameter_size: self.details.parameter_size.clone(),
            quantization: self.details.quantization_level.clone(),
            family: self.details.family.clone(),
        }
    }
}

/// Top-level response of `GET /api/tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OllamaTagsResponse {
    #[serde(default)]
    pub models: Vec<OllamaTagEntry>,
}

/// Request payload for `POST /api/show`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OllamaShowRequest {
    pub name: String,
}

/// Response payload of `POST /api/show`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OllamaShowResponse {
    #[serde(default)]
    pub modelfile: String,
    #[serde(default)]
    pub parameters: String,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub details: OllamaModelDetails,
}

/// Single chat message in Ollama `/api/chat` wire format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OllamaChatMessage {
    pub role: String,
    pub content: String,
}

impl From<&AiMessage> for OllamaChatMessage {
    fn from(m: &AiMessage) -> Self {
        let role = match m.role {
            AiRole::System => "system",
            AiRole::User => "user",
            AiRole::Assistant => "assistant",
            AiRole::Tool => "tool",
        };
        Self {
            role: role.to_string(),
            content: m.content.clone(),
        }
    }
}

/// Generation options forwarded to Ollama (`temperature`, `num_predict`, `num_ctx`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaOptions {
    pub temperature: f32,
    pub num_predict: i32,
    pub num_ctx: u32,
}

impl Default for OllamaOptions {
    fn default() -> Self {
        Self {
            temperature: 0.35,
            num_predict: 2048,
            num_ctx: 8192,
        }
    }
}

/// Request body for `POST /api/chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaChatRequest {
    pub model: String,
    pub messages: Vec<OllamaChatMessage>,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<OllamaOptions>,
}

/// Single NDJSON chunk line streamed from `POST /api/chat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OllamaChatChunk {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub message: Option<OllamaChatMessage>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub eval_count: Option<u64>,
    #[serde(default)]
    pub eval_duration: Option<u64>,
    #[serde(default)]
    pub prompt_eval_count: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
}

impl OllamaChatChunk {
    /// Computes tokens/sec from Ollama's nanosecond `eval_duration` telemetry when present.
    pub fn tokens_per_sec(&self) -> Option<f32> {
        let count = self.eval_count?;
        let ns = self.eval_duration?;
        if ns == 0 {
            return None;
        }
        Some((count as f64 / (ns as f64 / 1_000_000_000.0)) as f32)
    }
}

/// Request body for `POST /api/generate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OllamaGenerateRequest {
    pub model: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<OllamaOptions>,
}

/// Single NDJSON chunk line streamed from `POST /api/generate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OllamaGenerateChunk {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub response: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub eval_count: Option<u64>,
    #[serde(default)]
    pub eval_duration: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
}

impl OllamaGenerateChunk {
    pub fn tokens_per_sec(&self) -> Option<f32> {
        let count = self.eval_count?;
        let ns = self.eval_duration?;
        if ns == 0 {
            return None;
        }
        Some((count as f64 / (ns as f64 / 1_000_000_000.0)) as f32)
    }
}
