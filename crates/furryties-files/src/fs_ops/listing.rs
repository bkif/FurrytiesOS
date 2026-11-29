//! Async directory listing, rich file metadata, natural alphanumeric sorting,
//! extension MIME categorization, and human-readable byte formatting.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Filesystem node type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    Directory,
    File,
    Symlink,
    Other,
}

/// High-level MIME / icon category inferred from extension & kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileCategory {
    Directory,
    Code,
    Text,
    Image,
    Audio,
    Video,
    Archive,
    Document,
    Binary,
}

/// Metadata for a single directory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub size_bytes: u64,
    pub unix_mode: u32,
    pub modified: Option<DateTime<Utc>>,
    pub extension: Option<String>,
    pub symlink_target: Option<PathBuf>,
    pub category: FileCategory,
}

/// Directory listing sort column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortField {
    #[default]
    Name,
    Size,
    Modified,
    Extension,
}

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

/// Listing filter & sort options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListOptions {
    pub show_hidden: bool,
    pub dirs_first: bool,
    pub sort_field: SortField,
    pub sort_order: SortOrder,
    pub filter_text: String,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            dirs_first: true,
            sort_field: SortField::Name,
            sort_order: SortOrder::Ascending,
            filter_text: String::new(),
        }
    }
}

/// Lists entries in `dir` with default options (hidden visible for compatibility, dirs first, natural name order).
pub async fn list_dir(dir: &Path) -> Result<Vec<FileEntry>> {
    list_dir_with_options(
        dir,
        &ListOptions {
            show_hidden: true,
            ..Default::default()
        },
    )
    .await
}

/// Lists entries in `dir` applying visibility, filtering, and sorting rules.
pub async fn list_dir_with_options(dir: &Path, opts: &ListOptions) -> Result<Vec<FileEntry>> {
    let mut rd = tokio::fs::read_dir(dir).await?;
    let filter_lower = opts.filter_text.trim().to_ascii_lowercase();
    let mut entries = Vec::new();

    while let Some(item) = rd.next_entry().await? {
        let name = item.file_name().to_string_lossy().to_string();
        let is_hidden = name.starts_with('.');
        if !opts.show_hidden && is_hidden {
            continue;
        }
        if !filter_lower.is_empty() && !name.to_ascii_lowercase().contains(&filter_lower) {
            continue;
        }

        let path = item.path();
        let sym_meta = tokio::fs::symlink_metadata(&path).await.ok();
        let target_meta = tokio::fs::metadata(&path).await.ok();

        let is_symlink = sym_meta
            .as_ref()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let is_dir = target_meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let kind = if is_symlink {
            EntryKind::Symlink
        } else if is_dir {
            EntryKind::Directory
        } else if target_meta.as_ref().map(|m| m.is_file()).unwrap_or(false) {
            EntryKind::File
        } else {
            EntryKind::Other
        };

        let meta_ref = target_meta.as_ref().or(sym_meta.as_ref());
        let size_bytes = meta_ref.map(|m| m.len()).unwrap_or(0);
        let unix_mode = meta_ref.map(|m| m.permissions().mode()).unwrap_or(0);
        let modified = meta_ref
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from);
        let symlink_target = if is_symlink {
            tokio::fs::read_link(&path).await.ok()
        } else {
            None
        };
        let extension = if is_dir {
            None
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        };
        let category = categorize_entry(is_dir, extension.as_deref());

        entries.push(FileEntry {
            name,
            path,
            kind,
            is_dir,
            is_hidden,
            size_bytes,
            unix_mode,
            modified,
            extension,
            symlink_target,
            category,
        });
    }

    sort_entries(&mut entries, opts);
    Ok(entries)
}

/// Sorts `entries` in-place according to `opts`.
pub fn sort_entries(entries: &mut [FileEntry], opts: &ListOptions) {
    entries.sort_by(|a, b| {
        if opts.dirs_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let ord = match opts.sort_field {
            SortField::Name => natural_cmp(&a.name, &b.name),
            SortField::Size => a
                .size_bytes
                .cmp(&b.size_bytes)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortField::Modified => a
                .modified
                .cmp(&b.modified)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortField::Extension => a
                .extension
                .as_deref()
                .unwrap_or("")
                .cmp(b.extension.as_deref().unwrap_or(""))
                .then_with(|| natural_cmp(&a.name, &b.name)),
        };
        match opts.sort_order {
            SortOrder::Ascending => ord,
            SortOrder::Descending => ord.reverse(),
        }
    });
}

/// Natural human alphanumeric comparator (`file2.txt` < `file10.txt`, case-insensitive).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i0 = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let j0 = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let na = std::str::from_utf8(&ab[i0..i])
                .unwrap_or("0")
                .trim_start_matches('0');
            let nb = std::str::from_utf8(&bb[j0..j])
                .unwrap_or("0")
                .trim_start_matches('0');
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ca = ab[i].to_ascii_lowercase();
            let cb = bb[j].to_ascii_lowercase();
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

pub fn categorize_entry(is_dir: bool, ext: Option<&str>) -> FileCategory {
    if is_dir {
        return FileCategory::Directory;
    }
    match ext.unwrap_or("") {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "c" | "h" | "cpp" | "hpp" | "go" | "java"
        | "sh" | "bash" | "zsh" | "wgsl" | "glsl" | "toml" | "yaml" | "yml" | "json" | "css"
        | "html" | "sql" => FileCategory::Code,
        "txt" | "md" | "markdown" | "log" | "csv" | "ini" | "conf" | "cfg" => FileCategory::Text,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" => FileCategory::Image,
        "mp3" | "flac" | "ogg" | "wav" | "opus" | "m4a" => FileCategory::Audio,
        "mp4" | "mkv" | "webm" | "avi" | "mov" => FileCategory::Video,
        "tar" | "gz" | "tgz" | "xz" | "zst" | "bz2" | "zip" | "7z" | "rar" => FileCategory::Archive,
        "pdf" | "epub" | "odt" | "docx" => FileCategory::Document,
        _ => FileCategory::Binary,
    }
}

/// Formats byte counts cleanly (`1.4 MiB`, `512 B`, etc.).
pub fn format_human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut unit = 0;
    while val >= 1024.0 && unit + 1 < UNITS.len() {
        val /= 1024.0;
        unit += 1;
    }
    format!("{val:.1} {}", UNITS[unit])
}
