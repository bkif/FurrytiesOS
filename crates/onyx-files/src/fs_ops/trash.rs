//! FreeDesktop.org Trash specification v1.0 (`$XDG_DATA_HOME/Trash/{files,info}`)
//! implementation: safe move-to-trash, RFC 3986 `.trashinfo` encoding/parsing,
//! trash listing, restore-to-origin, and empty-trash.

use anyhow::{bail, Context, Result};
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

/// Parsed `.trashinfo` record describing an item inside the FreeDesktop Trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItem {
    pub trash_name: String,
    pub trashed_file_path: PathBuf,
    pub info_file_path: PathBuf,
    pub original_path: PathBuf,
    pub deletion_date: String,
    pub size_bytes: u64,
}

/// Manages a FreeDesktop-compliant Trash directory (defaults to `$XDG_DATA_HOME/Trash`).
#[derive(Debug, Clone)]
pub struct TrashBin {
    pub root: PathBuf,
}

impl TrashBin {
    pub fn default_xdg() -> Self {
        let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        Self {
            root: base.join("Trash"),
        }
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn files_dir(&self) -> PathBuf {
        self.root.join("files")
    }

    pub fn info_dir(&self) -> PathBuf {
        self.root.join("info")
    }

    fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(self.files_dir())?;
        fs::create_dir_all(self.info_dir())?;
        Ok(())
    }

    /// Moves `source` into the Trash bin and writes its `.trashinfo` metadata file.
    pub fn move_to_trash(&self, source: &Path) -> Result<TrashedItem> {
        if !source.exists() {
            bail!("cannot trash missing path '{}'", source.display());
        }
        self.ensure_dirs()?;

        let canonical = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        let base_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow::anyhow!("path has no valid filename"))?;

        let (trash_name, dst_file, info_path) = self.allocate_unique_slot(base_name);
        let deletion_date = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let encoded_path = percent_encode_path(&canonical.to_string_lossy());
        let info_content = format!(
            "[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n"
        );

        fs::write(&info_path, info_content)
            .with_context(|| format!("failed to write {}", info_path.display()))?;

        if let Err(rename_err) = fs::rename(source, &dst_file) {
            let _ = fs::remove_file(&info_path);
            return Err(rename_err.into());
        }

        let size_bytes = fs::metadata(&dst_file).map(|m| m.len()).unwrap_or(0);
        Ok(TrashedItem {
            trash_name,
            trashed_file_path: dst_file,
            info_file_path: info_path,
            original_path: canonical,
            deletion_date,
            size_bytes,
        })
    }

    /// Lists all valid trashed entries sorted newest-first.
    pub fn list(&self) -> Result<Vec<TrashedItem>> {
        let info_dir = self.info_dir();
        if !info_dir.exists() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for entry in fs::read_dir(&info_dir)?.flatten() {
            let info_path = entry.path();
            if info_path.extension().and_then(|e| e.to_str()) != Some("trashinfo") {
                continue;
            }
            let Some(trash_name) = info_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(ToString::to_string)
            else {
                continue;
            };
            let Ok(raw) = fs::read_to_string(&info_path) else {
                continue;
            };
            if let Some((orig, date)) = parse_trashinfo(&raw) {
                let trashed_file_path = self.files_dir().join(&trash_name);
                let size_bytes = fs::metadata(&trashed_file_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                items.push(TrashedItem {
                    trash_name,
                    trashed_file_path,
                    info_file_path: info_path,
                    original_path: PathBuf::from(orig),
                    deletion_date: date,
                    size_bytes,
                });
            }
        }
        items.sort_by(|a, b| b.deletion_date.cmp(&a.deletion_date));
        Ok(items)
    }

    /// Restores a trashed entry back to its original path (creating parent directories if needed).
    pub fn restore(&self, trash_name: &str) -> Result<PathBuf> {
        let info_path = self.info_dir().join(format!("{trash_name}.trashinfo"));
        let file_path = self.files_dir().join(trash_name);
        let raw = fs::read_to_string(&info_path)
            .with_context(|| format!("missing trashinfo for '{trash_name}'"))?;
        let (orig, _) = parse_trashinfo(&raw)
            .ok_or_else(|| anyhow::anyhow!("malformed .trashinfo for '{trash_name}'"))?;
        let orig_path = PathBuf::from(orig);
        if orig_path.exists() {
            bail!("restore destination '{}' already exists", orig_path.display());
        }
        if let Some(parent) = orig_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&file_path, &orig_path)?;
        let _ = fs::remove_file(&info_path);
        Ok(orig_path)
    }

    /// Permanently empties all files and metadata from the Trash bin.
    pub fn empty(&self) -> Result<usize> {
        let items = self.list()?;
        let count = items.len();
        for item in items {
            if item.trashed_file_path.is_dir() {
                let _ = fs::remove_dir_all(&item.trashed_file_path);
            } else {
                let _ = fs::remove_file(&item.trashed_file_path);
            }
            let _ = fs::remove_file(&item.info_file_path);
        }
        Ok(count)
    }

    fn allocate_unique_slot(&self, base_name: &str) -> (String, PathBuf, PathBuf) {
        let first_file = self.files_dir().join(base_name);
        let first_info = self.info_dir().join(format!("{base_name}.trashinfo"));
        if !first_file.exists() && !first_info.exists() {
            return (base_name.to_string(), first_file, first_info);
        }
        for n in 2..10_000u32 {
            let name = format!("{base_name}.{n}");
            let f = self.files_dir().join(&name);
            let i = self.info_dir().join(format!("{name}.trashinfo"));
            if !f.exists() && !i.exists() {
                return (name, f, i);
            }
        }
        (base_name.to_string(), first_file, first_info)
    }
}

/// Parses a FreeDesktop `.trashinfo` file into `(decoded_original_path, deletion_date)`.
pub fn parse_trashinfo(content: &str) -> Option<(String, String)> {
    let mut in_section = false;
    let mut path = None;
    let mut date = None;
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t == "[Trash Info]";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(p) = t.strip_prefix("Path=") {
            path = Some(percent_decode_path(p));
        } else if let Some(d) = t.strip_prefix("DeletionDate=") {
            date = Some(d.to_string());
        }
    }
    Some((path?, date?))
}

fn percent_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
