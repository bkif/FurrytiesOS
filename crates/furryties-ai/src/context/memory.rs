//! Token-budgeted sliding conversation memory preserving the pinned system prompt,
//! rolling compaction summary of evicted turns, and recent verbatim user/assistant exchanges.

use chrono::{DateTime, Utc};
use furryties_ipc::app_types::{AiMessage, AiRole};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Single timestamped conversation entry with estimated token weight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryTurn {
    pub role: AiRole,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    pub estimated_tokens: usize,
}

impl MemoryTurn {
    pub fn new(role: AiRole, content: impl Into<String>) -> Self {
        let text = content.into();
        let estimated_tokens = estimate_tokens(&text);
        Self {
            role,
            content: text,
            timestamp: Utc::now(),
            estimated_tokens,
        }
    }

    pub fn to_ipc_message(&self) -> AiMessage {
        AiMessage {
            role: self.role,
            content: self.content.clone(),
        }
    }
}

/// Heuristic BPE token estimator (~4 chars per token + per-message framing overhead).
pub fn estimate_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    let words = text.split_whitespace().count();
    let by_chars = chars.div_ceil(4);
    let by_words = (words * 4).div_ceil(3);
    by_chars.max(by_words) + 4
}

/// Sliding-window conversation memory enforcing a strict context token budget.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMemory {
    pub session_id: Uuid,
    pub token_budget: usize,
    pub system_prompt: String,
    pub rolling_summary: String,
    pub turns: Vec<MemoryTurn>,
    pub evicted_turns_count: usize,
}

impl ConversationMemory {
    pub fn new(token_budget: usize, system_prompt: impl Into<String>) -> Self {
        Self {
            session_id: Uuid::new_v4(),
            token_budget: token_budget.max(256),
            system_prompt: system_prompt.into(),
            rolling_summary: String::new(),
            turns: Vec::new(),
            evicted_turns_count: 0,
        }
    }

    pub fn set_system_prompt(&mut self, prompt: impl Into<String>) {
        self.system_prompt = prompt.into();
    }

    pub fn push(&mut self, role: AiRole, content: impl Into<String>) {
        self.turns.push(MemoryTurn::new(role, content));
        self.enforce_budget();
    }

    pub fn clear_turns(&mut self) {
        self.turns.clear();
        self.rolling_summary.clear();
        self.evicted_turns_count = 0;
    }

    /// Total estimated tokens currently occupied by system prompt + summary + active turns.
    pub fn total_tokens(&self) -> usize {
        let sys_tok = estimate_tokens(&self.system_prompt);
        let sum_tok = if self.rolling_summary.is_empty() {
            0
        } else {
            estimate_tokens(&self.rolling_summary)
        };
        let turn_tok: usize = self.turns.iter().map(|t| t.estimated_tokens).sum();
        sys_tok + sum_tok + turn_tok
    }

    /// Evicts oldest turns into a compact rolling summary until within `token_budget`,
    /// always keeping at least the most recent 2 turns (latest user/assistant pair).
    fn enforce_budget(&mut self) {
        while self.total_tokens() > self.token_budget && self.turns.len() > 2 {
            let evicted = self.turns.remove(0);
            self.evicted_turns_count += 1;
            let role_tag = match evicted.role {
                AiRole::User => "User",
                AiRole::Assistant => "Assistant",
                AiRole::Tool => "Tool",
                AiRole::System => "System",
            };
            let excerpt: String = evicted
                .content
                .split_whitespace()
                .take(18)
                .collect::<Vec<_>>()
                .join(" ");
            if !self.rolling_summary.is_empty() {
                self.rolling_summary.push_str(" | ");
            }
            self.rolling_summary
                .push_str(&format!("{role_tag}: {excerpt}"));

            // Cap rolling summary length so it never starves live turns
            let max_summary_chars = (self.token_budget / 2).max(200);
            if self.rolling_summary.len() > max_summary_chars {
                let cut = self.rolling_summary.len() - max_summary_chars;
                let safe_idx = self
                    .rolling_summary
                    .char_indices()
                    .find(|(i, _)| *i >= cut)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.rolling_summary = format!("...{}", &self.rolling_summary[safe_idx..]);
            }
        }
    }

    /// Exports the final ordered [`AiMessage`] vector ready to send to Ollama `/api/chat`.
    pub fn build_prompt_messages(&self) -> Vec<AiMessage> {
        let mut out = Vec::with_capacity(self.turns.len() + 2);
        if !self.system_prompt.trim().is_empty() {
            out.push(AiMessage {
                role: AiRole::System,
                content: self.system_prompt.clone(),
            });
        }
        if !self.rolling_summary.is_empty() {
            out.push(AiMessage {
                role: AiRole::System,
                content: format!(
                    "[Earlier conversation summary ({} compacted turn(s))]: {}",
                    self.evicted_turns_count, self.rolling_summary
                ),
            });
        }
        for t in &self.turns {
            out.push(t.to_ipc_message());
        }
        out
    }
}
