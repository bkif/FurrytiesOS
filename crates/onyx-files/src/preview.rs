//! Async text/code preview loader for the file manager preview pane.

use std::path::Path;

/// Reads up to `max_bytes` of UTF-8 text from `path` for quick preview.
pub async fn load_text_preview(path: &Path, max_bytes: usize) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let slice = if bytes.len() > max_bytes {
        &bytes[..max_bytes]
    } else {
        &bytes
    };
    std::str::from_utf8(slice).ok().map(|s| s.to_string())
}
