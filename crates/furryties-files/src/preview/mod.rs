//! Unified file preview dispatcher supporting syntax-highlighted source code,
//! plain text, header-only image metadata, TAR/ZIP archive inspection, binary
//! hex dumps, directory summaries, and explicit Loading/Empty/Error states.

pub mod hex;
pub mod image_meta;
pub mod syntax;
pub mod text;
pub mod video_meta;

use crate::fs_ops::archive::{inspect_archive, ArchiveSummary};
use crate::fs_ops::listing::{categorize_entry, FileCategory};
use crate::preview::hex::{format_hex_dump, HexPreview};
use crate::preview::image_meta::{inspect_image_metadata, ImageMetadata};
use crate::preview::syntax::{highlight_line, SyntaxSpan};
use crate::preview::text::{load_structured_text_preview, TextPreview};
use std::path::Path;

pub use crate::preview::text::load_text_preview;

/// Explicit preview panel state.
#[derive(Debug, Clone)]
pub enum FilePreview {
    Loading,
    Empty,
    DirectorySummary {
        item_count: usize,
        dir_count: usize,
        file_count: usize,
    },
    HighlightedCode {
        language: String,
        lines: Vec<Vec<SyntaxSpan>>,
        truncated: bool,
    },
    PlainText(TextPreview),
    Image(ImageMetadata),
    Archive(ArchiveSummary),
    Hex(HexPreview),
    Error(String),
}

/// Asynchronously inspects `path` and produces the best-suited [`FilePreview`].
pub async fn load_preview(path: &Path, max_text_bytes: usize) -> FilePreview {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(e) => return FilePreview::Error(e.to_string()),
    };

    if meta.is_dir() {
        let mut dir_count = 0usize;
        let mut file_count = 0usize;
        if let Ok(mut rd) = tokio::fs::read_dir(path).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                if entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
                    dir_count += 1;
                } else {
                    file_count += 1;
                }
            }
        }
        return FilePreview::DirectorySummary {
            item_count: dir_count + file_count,
            dir_count,
            file_count,
        };
    }

    if meta.len() == 0 {
        return FilePreview::Empty;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    let category = categorize_entry(false, ext.as_deref());

    match category {
        FileCategory::Image => {
            if let Some(img) = inspect_image_metadata(path) {
                return FilePreview::Image(img);
            }
        }
        FileCategory::Archive => {
            if let Ok(arch) = inspect_archive(path) {
                return FilePreview::Archive(arch);
            }
        }
        FileCategory::Code => {
            if let Some(txt) = load_structured_text_preview(path, max_text_bytes).await {
                let lang = ext.clone().unwrap_or_else(|| "txt".into());
                let lines = txt
                    .lines
                    .iter()
                    .take(200)
                    .map(|l| highlight_line(&lang, l))
                    .collect();
                return FilePreview::HighlightedCode {
                    language: lang,
                    lines,
                    truncated: txt.truncated,
                };
            }
        }
        FileCategory::Text => {
            if let Some(txt) = load_structured_text_preview(path, max_text_bytes).await {
                return FilePreview::PlainText(txt);
            }
        }
        _ => {
            if let Some(txt) = load_structured_text_preview(path, max_text_bytes).await {
                return FilePreview::PlainText(txt);
            }
        }
    }

    match tokio::fs::read(path).await {
        Ok(bytes) => FilePreview::Hex(format_hex_dump(&bytes, 512)),
        Err(e) => FilePreview::Error(e.to_string()),
    }
}
