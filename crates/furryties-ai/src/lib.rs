//! `furryties-ai` — Local-first FurrytiesOS AI Assistant powered by Ollama with
//! zero-dependency chunked NDJSON streaming, BM25 local workspace RAG,
//! token-budgeted sliding conversation memory, sandboxed OS tool-call approval,
//! and Liquid Glass `furryties-ui` drawer.

pub mod actions;
pub mod bm25_rag;
pub mod context;
pub mod conversation_store;
pub mod ollama;
pub mod ui;

use actions::ToolExecutor;
use anyhow::Result;
use context::{build_system_prompt, ConversationMemory, SystemPromptConfig, WorkspaceRagIndex};
use ollama::{OllamaChatMessage, OllamaChatRequest, OllamaClient, OllamaClientConfig, OllamaOptions};
use furryties_ipc::app_types::{AiRole, AiStreamChunkPayload, ServiceState};
use furryties_ipc::protocol::Request;
use furryties_ipc::types::{SystemStatus, ThemeTokens};
use furryties_ui::layout::compute_layout;
use furryties_ui::math::{Rect, Vec2};
use furryties_ui::renderer::pipeline::RenderBatch;
use std::path::Path;
use ui::{build_ai_ui, AiUiState};

/// Outcome of submitting a user prompt to `AiApp`.
#[derive(Debug, Clone)]
pub struct PromptTurnResult {
    pub reply_text: String,
    pub chunks_received: usize,
    pub tokens_per_sec: Option<f32>,
    pub immediate_ipc_requests: Vec<Request>,
    pub pending_confirmations: usize,
}

/// Top-level `furryties-ai` assistant application state.
pub struct AiApp {
    pub client: OllamaClient,
    pub memory: ConversationMemory,
    pub rag: WorkspaceRagIndex,
    pub executor: ToolExecutor,
    pub prompt_cfg: SystemPromptConfig,
    pub system_status: Option<SystemStatus>,
    pub ui: AiUiState,
    pub theme: ThemeTokens,
}

impl AiApp {
    pub fn new(config: OllamaClientConfig, model: impl Into<String>, token_budget: usize) -> Self {
        let model_name = model.into();
        let prompt_cfg = SystemPromptConfig::default();
        let sys_prompt = build_system_prompt(None, &[], &prompt_cfg);
        Self {
            client: OllamaClient::new(config),
            memory: ConversationMemory::new(token_budget, sys_prompt),
            rag: WorkspaceRagIndex::new(),
            executor: ToolExecutor::default(),
            prompt_cfg,
            system_status: None,
            ui: AiUiState {
                active_model: model_name,
                ..Default::default()
            },
            theme: ThemeTokens::default(),
        }
    }

    /// Indexes a local directory into the BM25 workspace RAG store.
    pub fn index_workspace(&mut self, root: &Path) -> usize {
        self.rag.index_directory(root, 24, 6, 400)
    }

    /// Updates live OS telemetry injected into the system prompt.
    pub fn update_system_status(&mut self, status: SystemStatus) {
        self.system_status = Some(status);
    }

    /// Refreshes locally available models from Ollama, transitioning gracefully to
    /// `ServiceState::HardwareFallback` if Ollama is offline.
    pub async fn refresh_models(&mut self) -> bool {
        self.ui.service_state = ServiceState::Loading;
        match self.client.list_models().await {
            Ok(models) => {
                if let Some(first) = models.first() {
                    if !models.iter().any(|m| m.name == self.ui.active_model) {
                        self.ui.active_model = first.name.clone();
                    }
                }
                self.ui.available_models = models;
                self.ui.service_state = if self.ui.available_models.is_empty() {
                    ServiceState::Empty
                } else {
                    ServiceState::Ready(())
                };
                true
            }
            Err(err) => {
                self.ui.service_state = ServiceState::HardwareFallback {
                    data: (),
                    reason: format!("Ollama offline ({err})"),
                };
                false
            }
        }
    }

    /// Submits a user prompt with optional RAG augmentation, streams the Ollama reply,
    /// records conversation memory, and ingests any embedded `furryties-tool` invocations.
    pub async fn ask_streaming<F>(
        &mut self,
        user_prompt: &str,
        rag_top_k: usize,
        mut on_chunk: F,
    ) -> Result<PromptTurnResult>
    where
        F: FnMut(&AiStreamChunkPayload),
    {
        let snippets = if rag_top_k > 0 {
            self.rag.query(user_prompt, rag_top_k)
        } else {
            Vec::new()
        };
        self.ui.active_citations = snippets.clone();

        let sys_prompt =
            build_system_prompt(self.system_status.as_ref(), &snippets, &self.prompt_cfg);
        self.memory.set_system_prompt(sys_prompt);
        self.memory.push(AiRole::User, user_prompt);

        let messages: Vec<OllamaChatMessage> = self
            .memory
            .build_prompt_messages()
            .iter()
            .map(OllamaChatMessage::from)
            .collect();

        let req = OllamaChatRequest {
            model: self.ui.active_model.clone(),
            messages,
            stream: true,
            options: Some(OllamaOptions {
                num_ctx: self.memory.token_budget as u32,
                ..Default::default()
            }),
        };

        self.ui.service_state = ServiceState::Loading;
        self.ui.streaming_reply = Some(String::new());

        let mut chunks_received = 0usize;
        let mut tps: Option<f32> = None;
        let session_id = self.memory.session_id;

        let full_reply = self
            .client
            .chat_stream(session_id, &req, |chunk| {
                chunks_received += 1;
                if let Some(rate) = chunk.tokens_per_sec {
                    tps = Some(rate);
                }
                if let Some(ref mut draft) = self.ui.streaming_reply {
                    draft.push_str(&chunk.delta);
                }
                on_chunk(&chunk);
            })
            .await;

        self.ui.streaming_reply = None;

        match full_reply {
            Ok(reply_text) => {
                self.ui.last_tokens_per_sec = tps;
                self.ui.service_state = ServiceState::Ready(());
                self.memory.push(AiRole::Assistant, &reply_text);
                let immediate = self.executor.ingest_assistant_response(&reply_text);
                Ok(PromptTurnResult {
                    reply_text,
                    chunks_received,
                    tokens_per_sec: tps,
                    immediate_ipc_requests: immediate,
                    pending_confirmations: self.executor.pending.len(),
                })
            }
            Err(err) => {
                self.ui.service_state = ServiceState::Error(err.to_string());
                Err(err)
            }
        }
    }

    /// Renders a single Liquid Glass UI frame of `furryties-ai` into an `furryties-ui` [`RenderBatch`].
    pub fn render_frame(&self, viewport: Vec2) -> RenderBatch {
        let root = build_ai_ui(&self.memory, &self.executor.pending, &self.ui, &self.theme);
        let layout = compute_layout(
            &root.to_layout_node(),
            Rect::new(0.0, 0.0, viewport.x, viewport.y),
        );
        let mut batch = RenderBatch::new();
        batch.emit_tree(&root, &layout, &self.theme);
        batch
    }
}
