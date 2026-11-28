//! Bounded UTF-8 text preview loader with binary NUL-byte sniffing, line counting,
//! and truncation metadata.

use std::path::Path;

/// Loaded text preview payload with metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPreview {
    pub lines: Vec<String>,
    pub total_bytes_read: usize,
    pub truncated: bool,
    pub line_ending: &'static str,
}

/// Reads up to `max_bytes` of UTF-8 text from `path`, returning `None` if unreadable or binary.
pub async fn load_text_preview(path: &Path, max_bytes: usize) -> Option<String> {
    let preview = load_structured_text_preview(path, max_bytes).await?;
    Some(preview.lines.join("\n"))
}

pub async fn load_structured_text_preview(path: &Path, max_bytes: usize) -> Option<TextPreview> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let truncated = bytes.len() > max_bytes;
    let slice = if truncated {
        &bytes[..max_bytes]
    } else {
        &bytes[..]
    };
    if slice.iter().take(1024).any(|&b| b == 0) {
        return None;
    }
    let text = String::from_utf8_lossy(slice);
    let line_ending = if text.contains("\r\n") { "CRLF" } else { "LF" };
    let lines = text.lines().map(ToString::to_string).collect();
    Some(TextPreview {
        lines,
        total_bytes_read: slice.len(),
        truncated,
        line_ending,
    })
}
