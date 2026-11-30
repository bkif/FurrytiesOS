//! Language Server Protocol (LSP 3.17) subsystem for `furryties-code`.

pub mod client;
pub mod completion;
pub mod diagnostics;
pub mod jsonrpc;
pub mod protocol;

pub use client::{file_uri_to_path, path_to_file_uri, LspClientSession, LspLifecycle};
pub use completion::{expand_snippet, is_trigger_char, rank_completions, RankedCompletion};
pub use diagnostics::DiagnosticStore;
pub use protocol::{
    encode_lsp_frame, CompletionKind, JsonRpcMessage, LspCompletionItem, LspDiagnostic,
    LspFrameDecoder, LspPosition, LspRange, LspSeverity,
};
