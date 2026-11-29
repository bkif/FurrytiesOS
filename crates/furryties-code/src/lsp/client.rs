//! Stateful LSP 3.17 client session managing lifecycle, document sync,
//! pending request correlation, and incoming `publishDiagnostics` routing.

use crate::lsp::diagnostics::DiagnosticStore;
use crate::lsp::protocol::{
    encode_lsp_frame, JsonRpcMessage, LspDiagnostic, LspPosition, LspRange, LspSeverity,
};
use crate::syntax::LanguageId;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Lifecycle state of an attached language server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LspLifecycle {
    #[default]
    Disconnected,
    Initializing,
    Ready,
    Shutdown,
}

/// Stateful client session generating framed JSON-RPC messages and routing server replies.
#[derive(Debug)]
pub struct LspClientSession {
    pub server_name: String,
    pub workspace_root: PathBuf,
    pub lifecycle: LspLifecycle,
    next_id: u64,
    pending_methods: BTreeMap<u64, String>,
    pub diagnostics: DiagnosticStore,
}

impl LspClientSession {
    pub fn new(server_name: impl Into<String>, workspace_root: PathBuf) -> Self {
        Self {
            server_name: server_name.into(),
            workspace_root,
            lifecycle: LspLifecycle::Disconnected,
            next_id: 1,
            pending_methods: BTreeMap::new(),
            diagnostics: DiagnosticStore::new(),
        }
    }

    pub fn build_initialize_request(&mut self) -> (u64, JsonRpcMessage) {
        let id = self.alloc_id("initialize");
        self.lifecycle = LspLifecycle::Initializing;
        let root_uri = path_to_file_uri(&self.workspace_root);
        let msg = JsonRpcMessage::request(
            id,
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "clientInfo": { "name": "furryties-code", "version": env!("CARGO_PKG_VERSION") },
                "capabilities": {
                    "textDocument": {
                        "completion": { "completionItem": { "snippetSupport": true } },
                        "publishDiagnostics": { "relatedInformation": true },
                        "hover": { "contentFormat": ["markdown", "plaintext"] }
                    }
                }
            }),
        );
        (id, msg)
    }

    pub fn build_did_open(
        &self,
        path: &Path,
        language: LanguageId,
        version: u64,
        text: &str,
    ) -> JsonRpcMessage {
        JsonRpcMessage::notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": path_to_file_uri(path),
                    "languageId": language.lsp_id(),
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    pub fn build_did_change(&self, path: &Path, version: u64, full_text: &str) -> JsonRpcMessage {
        JsonRpcMessage::notification(
            "textDocument/didChange",
            json!({
                "textDocument": {
                    "uri": path_to_file_uri(path),
                    "version": version,
                },
                "contentChanges": [{ "text": full_text }]
            }),
        )
    }

    pub fn build_did_save(&self, path: &Path) -> JsonRpcMessage {
        JsonRpcMessage::notification(
            "textDocument/didSave",
            json!({
                "textDocument": { "uri": path_to_file_uri(path) }
            }),
        )
    }

    pub fn build_completion_request(
        &mut self,
        path: &Path,
        pos: LspPosition,
    ) -> (u64, JsonRpcMessage) {
        let id = self.alloc_id("textDocument/completion");
        let msg = JsonRpcMessage::request(
            id,
            "textDocument/completion",
            json!({
                "textDocument": { "uri": path_to_file_uri(path) },
                "position": pos,
            }),
        );
        (id, msg)
    }

    /// Processes an incoming JSON-RPC message from the language server.
    /// Returns optional outgoing follow-up frame (e.g. `initialized` notification).
    pub fn handle_incoming(&mut self, msg: &JsonRpcMessage) -> Option<Vec<u8>> {
        if let Some(id) = msg.id {
            if let Some(method) = self.pending_methods.remove(&id) {
                if method == "initialize" && msg.error.is_none() {
                    self.lifecycle = LspLifecycle::Ready;
                    let notif = JsonRpcMessage::notification("initialized", json!({}));
                    return encode_lsp_frame(&notif).ok();
                }
            }
        }

        if msg.method.as_deref() == Some("textDocument/publishDiagnostics") {
            if let Some(params) = &msg.params {
                if let Some(uri) = params.get("uri").and_then(|v| v.as_str()) {
                    let path = file_uri_to_path(uri);
                    let mut list = Vec::new();
                    if let Some(arr) = params.get("diagnostics").and_then(|v| v.as_array()) {
                        for item in arr {
                            if let Some(diag) = parse_diagnostic_value(item) {
                                list.push(diag);
                            }
                        }
                    }
                    self.diagnostics.set_for_file(path, list);
                }
            }
        }
        None
    }

    pub fn pending_count(&self) -> usize {
        self.pending_methods.len()
    }

    fn alloc_id(&mut self, method: &str) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending_methods.insert(id, method.to_string());
        id
    }
}

pub fn path_to_file_uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

pub fn file_uri_to_path(uri: &str) -> PathBuf {
    PathBuf::from(uri.strip_prefix("file://").unwrap_or(uri))
}

fn parse_diagnostic_value(val: &serde_json::Value) -> Option<LspDiagnostic> {
    let range_v = val.get("range")?;
    let start_v = range_v.get("start")?;
    let end_v = range_v.get("end")?;
    let range = LspRange {
        start: LspPosition {
            line: start_v.get("line")?.as_u64()? as u32,
            character: start_v.get("character")?.as_u64()? as u32,
        },
        end: LspPosition {
            line: end_v.get("line")?.as_u64()? as u32,
            character: end_v.get("character")?.as_u64()? as u32,
        },
    };
    let sev = val
        .get("severity")
        .and_then(|v| v.as_u64())
        .map(|s| LspSeverity::from_u8(s as u8))
        .unwrap_or(LspSeverity::Error);
    let message = val.get("message")?.as_str()?.to_string();
    let code = val.get("code").map(|c| {
        c.as_str()
            .map(String::from)
            .unwrap_or_else(|| c.to_string())
    });
    let source = val.get("source").and_then(|s| s.as_str()).map(String::from);
    Some(LspDiagnostic {
        range,
        severity: sev,
        code,
        source,
        message,
    })
}
