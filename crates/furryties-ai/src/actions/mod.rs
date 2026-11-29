//! Sandboxed FurrytiesOS tool-call parsing, allowlist risk classification, confirmation queue,
//! and IPC request dispatch.

pub mod executor;
pub mod parser;
pub mod safety;

pub use executor::{AuditOutcome, PendingToolAction, ToolAuditEntry, ToolExecutor};
pub use parser::{extract_tool_calls, strip_tool_blocks, ParsedToolCall};
pub use safety::{classify_and_validate, ToolRiskLevel, ToolSafetyVerdict};
