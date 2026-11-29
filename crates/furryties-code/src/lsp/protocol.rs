//! LSP 3.17 JSON-RPC 2.0 wire types and `Content-Length` streaming framer.

use furryties_ipc::app_types::DiagnosticLevel;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Framing or JSON-RPC decode error.
#[derive(Debug, Error)]
pub enum LspProtocolError {
    #[error("missing Content-Length header in LSP frame")]
    MissingContentLength,
    #[error("invalid Content-Length header: {0}")]
    InvalidContentLength(String),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Zero-based line/character LSP position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub struct LspPosition {
    pub line: u32,
    pub character: u32,
}

/// Half-open LSP range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

/// LSP diagnostic severity (1=Error, 2=Warning, 3=Information, 4=Hint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LspSeverity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl LspSeverity {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }

    pub fn to_ipc(self) -> DiagnosticLevel {
        match self {
            Self::Error => DiagnosticLevel::Error,
            Self::Warning => DiagnosticLevel::Warning,
            Self::Information => DiagnosticLevel::Information,
            Self::Hint => DiagnosticLevel::Hint,
        }
    }

    pub fn gutter_glyph(self) -> &'static str {
        match self {
            Self::Error => "●",
            Self::Warning => "▲",
            Self::Information => "ℹ",
            Self::Hint => "·",
        }
    }
}

/// Single LSP diagnostic published for a document URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspDiagnostic {
    pub range: LspRange,
    pub severity: LspSeverity,
    pub code: Option<String>,
    pub source: Option<String>,
    pub message: String,
}

/// Completion item returned by `textDocument/completion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspCompletionItem {
    pub label: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
    pub insert_text: Option<String>,
    pub is_snippet: bool,
    pub sort_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompletionKind {
    Method,
    Function,
    Constructor,
    Field,
    Variable,
    Class,
    Interface,
    Module,
    Property,
    Keyword,
    Snippet,
    Struct,
    Enum,
    Constant,
    #[default]
    Text,
}

impl CompletionKind {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Method | Self::Function | Self::Constructor => "fn",
            Self::Field | Self::Property => "fd",
            Self::Variable => "vr",
            Self::Class | Self::Struct => "st",
            Self::Interface => "tr",
            Self::Module => "md",
            Self::Keyword => "kw",
            Self::Snippet => "sn",
            Self::Enum => "en",
            Self::Constant => "cn",
            Self::Text => "tx",
        }
    }
}

/// JSON-RPC 2.0 envelope exchanged with a language server over stdio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcMessage {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
}

impl JsonRpcMessage {
    pub fn request(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            method: Some(method.into()),
            params: Some(params),
            result: None,
            error: None,
        }
    }

    pub fn notification(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: None,
            method: Some(method.into()),
            params: Some(params),
            result: None,
            error: None,
        }
    }

    pub fn response(id: u64, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            method: None,
            params: None,
            result: Some(result),
            error: None,
        }
    }
}

/// Encodes a [`JsonRpcMessage`] using LSP `Content-Length` framing.
pub fn encode_lsp_frame(msg: &JsonRpcMessage) -> Result<Vec<u8>, LspProtocolError> {
    let body = serde_json::to_vec(msg)?;
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(header.len() + body.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Incremental streaming decoder for `Content-Length` framed LSP byte streams.
#[derive(Debug, Default)]
pub struct LspFrameDecoder {
    buf: Vec<u8>,
}

impl LspFrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Attempts to decode the next complete [`JsonRpcMessage`] from the internal buffer.
    pub fn next_message(&mut self) -> Result<Option<JsonRpcMessage>, LspProtocolError> {
        let Some(sep_idx) = find_header_end(&self.buf) else {
            return Ok(None);
        };
        let header_str = String::from_utf8_lossy(&self.buf[..sep_idx]);
        let mut content_len: Option<usize> = None;
        for line in header_str.split("\r\n") {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-length") {
                    let parsed = v
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| LspProtocolError::InvalidContentLength(v.trim().into()))?;
                    content_len = Some(parsed);
                }
            }
        }
        let body_len = content_len.ok_or(LspProtocolError::MissingContentLength)?;
        let body_start = sep_idx + 4;
        let frame_end = body_start + body_len;
        if self.buf.len() < frame_end {
            return Ok(None);
        }
        let body = self.buf[body_start..frame_end].to_vec();
        self.buf.drain(..frame_end);
        let msg = serde_json::from_slice::<JsonRpcMessage>(&body)?;
        Ok(Some(msg))
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}
