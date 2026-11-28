//! Context engineering subsystem: dynamic system prompts, token-budgeted conversation memory,
//! and local workspace BM25 RAG retrieval.

pub mod memory;
pub mod rag;
pub mod system_prompt;

pub use memory::{estimate_tokens, ConversationMemory, MemoryTurn};
pub use rag::{tokenize, RagChunk, RagSnippet, WorkspaceRagIndex};
pub use system_prompt::{build_system_prompt, SystemPromptConfig};
