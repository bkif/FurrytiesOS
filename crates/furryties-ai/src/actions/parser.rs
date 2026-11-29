//! Structured tool-call parser extracting sandboxed FurrytiesOS tool invocations from
//! assistant replies (both fenced ` ```furryties-tool { ... } ``` ` blocks and raw JSON envelopes).

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Raw tool invocation extracted from an LLM response before safety classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolCall {
    pub tool: String,
    #[serde(default)]
    pub args: Value,
    #[serde(skip)]
    pub raw_json: String,
}

/// Extracts all valid tool calls embedded in an assistant message.
///
/// Supports:
/// 1. Fenced blocks: ` ```furryties-tool\n{"tool": "set_profile", "args": {"profile": "gaming"}}\n``` `
/// 2. Fenced JSON blocks containing `"tool"` key: ` ```json\n{"tool": "...", "args": {...}}\n``` `
/// 3. Bare single-object JSON envelope when the entire trimmed reply is a JSON tool call.
pub fn extract_tool_calls(assistant_text: &str) -> Vec<ParsedToolCall> {
    let mut calls = Vec::new();

    let fenced_re = Regex::new(r"(?s)```(?:furryties-tool|json)\s*\n(.*?)\n```").unwrap();
    for cap in fenced_re.captures_iter(assistant_text) {
        let body = cap.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if let Some(parsed) = try_parse_envelope(body) {
            calls.push(parsed);
        }
    }

    if calls.is_empty() {
        let trimmed = assistant_text.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Some(parsed) = try_parse_envelope(trimmed) {
                calls.push(parsed);
            }
        }
    }

    calls
}

fn try_parse_envelope(raw: &str) -> Option<ParsedToolCall> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let obj = val.as_object()?;
    let tool = obj
        .get("tool")
        .or_else(|| obj.get("name"))
        .and_then(|v| v.as_str())?
        .trim()
        .to_ascii_lowercase();
    if tool.is_empty() {
        return None;
    }
    let args = obj
        .get("args")
        .or_else(|| obj.get("arguments"))
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

    Some(ParsedToolCall {
        tool,
        args,
        raw_json: raw.to_string(),
    })
}

/// Strips ` ```furryties-tool ... ``` ` blocks from assistant output for clean chat rendering.
pub fn strip_tool_blocks(assistant_text: &str) -> String {
    let fenced_re = Regex::new(r"(?s)```furryties-tool\s*\n.*?\n```").unwrap();
    fenced_re.replace_all(assistant_text, "").trim().to_string()
}
