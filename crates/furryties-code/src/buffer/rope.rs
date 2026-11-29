//! Chunked UTF-8 text buffer with cached line-start byte offsets, O(log N)
//! byte <-> (line, col) conversion, atomic file load/save, and slice access.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Chunk size target (4 KiB) for piece-chunk splitting.
const CHUNK_TARGET: usize = 4096;

/// Detected or configured line-ending style of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }
}

/// Chunked UTF-8 rope-backed document buffer with O(log N) line index lookup.
#[derive(Debug, Clone)]
pub struct TextBuffer {
    chunks: Vec<String>,
    /// Byte offset of the start of each chunk (len == chunks.len()).
    chunk_offsets: Vec<usize>,
    /// Byte offset of the start of every line (`line_starts[0] == 0`).
    line_starts: Vec<usize>,
    total_bytes: usize,
    pub line_ending: LineEnding,
    pub path: Option<PathBuf>,
    pub version: u64,
    pub dirty: bool,
}

impl TextBuffer {
    pub fn new() -> Self {
        Self::from_str_content("")
    }

    pub fn from_str_content(text: &str) -> Self {
        let line_ending = if text.contains("\r\n") {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        };
        let mut buf = Self {
            chunks: Vec::new(),
            chunk_offsets: Vec::new(),
            line_starts: vec![0],
            total_bytes: 0,
            line_ending,
            path: None,
            version: 1,
            dirty: false,
        };
        buf.rebuild_from_str(text);
        buf
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let raw = fs::read_to_string(p)
            .with_context(|| format!("failed to read text file {}", p.display()))?;
        let mut buf = Self::from_str_content(&raw);
        buf.path = Some(p.to_path_buf());
        buf.dirty = false;
        Ok(buf)
    }

    /// Saves atomically via temporary sibling file + rename.
    pub fn save(&mut self) -> Result<PathBuf> {
        let target = self
            .path
            .clone()
            .ok_or_else(|| anyhow::anyhow!("cannot save unnamed buffer without path"))?;
        self.save_as(&target)?;
        Ok(target)
    }

    pub fn save_as(&mut self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp = path.with_extension("furryties-tmp");
        let full = self.to_string_content();
        fs::write(&tmp, full.as_bytes())
            .with_context(|| format!("failed to write temp file {}", tmp.display()))?;
        fs::rename(&tmp, path)
            .with_context(|| format!("failed to commit save to {}", path.display()))?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    pub fn len_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn is_empty(&self) -> bool {
        self.total_bytes == 0
    }

    pub fn len_lines(&self) -> usize {
        self.line_starts.len()
    }

    /// Returns the full document content as a contiguous `String`.
    pub fn to_string_content(&self) -> String {
        let mut out = String::with_capacity(self.total_bytes);
        for c in &self.chunks {
            out.push_str(c);
        }
        out
    }

    /// Clamps `byte_idx` to a valid UTF-8 character boundary within `0..=total_bytes`.
    pub fn clamp_char_boundary(&self, byte_idx: usize) -> usize {
        if byte_idx >= self.total_bytes {
            return self.total_bytes;
        }
        let (ci, local) = self.locate_chunk(byte_idx);
        let chunk = &self.chunks[ci];
        let mut pos = local.min(chunk.len());
        while pos > 0 && !chunk.is_char_boundary(pos) {
            pos -= 1;
        }
        self.chunk_offsets[ci] + pos
    }

    /// Returns the UTF-8 slice covering `[start..end)` byte offsets.
    pub fn slice(&self, start: usize, end: usize) -> String {
        let s = self.clamp_char_boundary(start);
        let e = self.clamp_char_boundary(end.max(s));
        if s == e {
            return String::new();
        }
        let mut out = String::with_capacity(e - s);
        let (mut ci, mut local_s) = self.locate_chunk(s);
        let mut remaining = e - s;
        while remaining > 0 && ci < self.chunks.len() {
            let chunk = &self.chunks[ci];
            let avail = chunk.len().saturating_sub(local_s);
            let take = avail.min(remaining);
            out.push_str(&chunk[local_s..local_s + take]);
            remaining -= take;
            ci += 1;
            local_s = 0;
        }
        out
    }

    /// Returns line `line_idx` (0-based) without trailing `\n` or `\r\n`.
    pub fn line(&self, line_idx: usize) -> Option<String> {
        let start = *self.line_starts.get(line_idx)?;
        let end = self
            .line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(self.total_bytes);
        let mut s = self.slice(start, end);
        if s.ends_with('\n') {
            s.pop();
            if s.ends_with('\r') {
                s.pop();
            }
        }
        Some(s)
    }

    /// Returns the starting byte offset of `line_idx` (0-based).
    pub fn line_to_byte(&self, line_idx: usize) -> usize {
        if line_idx >= self.line_starts.len() {
            self.total_bytes
        } else {
            self.line_starts[line_idx]
        }
    }

    /// Returns the ending byte offset (before newline) of `line_idx` (0-based).
    pub fn line_end_byte(&self, line_idx: usize) -> usize {
        let start = self.line_to_byte(line_idx);
        let next = self
            .line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(self.total_bytes);
        let seg = self.slice(start, next);
        let trimmed = seg.trim_end_matches(['\r', '\n']);
        start + trimmed.len()
    }

    /// Converts a byte offset into `(line_idx, char_col)` (both 0-based) in O(log L).
    pub fn byte_to_line_col(&self, byte_idx: usize) -> (usize, usize) {
        let clamped = self.clamp_char_boundary(byte_idx);
        let line = match self.line_starts.binary_search(&clamped) {
            Ok(exact) => exact,
            Err(insert_pos) => insert_pos.saturating_sub(1),
        };
        let line_start = self.line_starts[line];
        let prefix = self.slice(line_start, clamped);
        (line, prefix.chars().count())
    }

    /// Converts `(line_idx, char_col)` (0-based) to a valid UTF-8 byte offset.
    pub fn line_col_to_byte(&self, line_idx: usize, char_col: usize) -> usize {
        let clamped_line = line_idx.min(self.line_starts.len().saturating_sub(1));
        let start = self.line_starts[clamped_line];
        let text = self.line(clamped_line).unwrap_or_default();
        let byte_col = text
            .char_indices()
            .nth(char_col)
            .map(|(b, _)| b)
            .unwrap_or(text.len());
        start + byte_col
    }

    /// Inserts `text` at `byte_idx`, splitting oversized chunks and updating line index.
    pub fn insert(&mut self, byte_idx: usize, text: &str) -> usize {
        if text.is_empty() {
            return self.clamp_char_boundary(byte_idx);
        }
        let pos = self.clamp_char_boundary(byte_idx);
        if self.chunks.is_empty() {
            self.rebuild_from_str(text);
        } else {
            let (ci, local) = self.locate_chunk(pos);
            self.chunks[ci].insert_str(local, text);
            self.rebalance_chunk(ci);
            self.reindex();
        }
        self.version = self.version.saturating_add(1);
        self.dirty = true;
        pos + text.len()
    }

    /// Deletes the byte range `[start..end)` and returns the deleted UTF-8 text.
    pub fn delete(&mut self, start: usize, end: usize) -> String {
        let s = self.clamp_char_boundary(start);
        let e = self.clamp_char_boundary(end.max(s));
        if s == e {
            return String::new();
        }
        let removed = self.slice(s, e);
        let (start_ci, start_local) = self.locate_chunk(s);
        let (end_ci, end_local) = self.locate_chunk(e);

        if start_ci == end_ci {
            self.chunks[start_ci].replace_range(start_local..end_local, "");
        } else {
            let tail = self.chunks[end_ci][end_local..].to_string();
            self.chunks[start_ci].truncate(start_local);
            self.chunks[start_ci].push_str(&tail);
            self.chunks.drain(start_ci + 1..=end_ci);
        }
        self.chunks.retain(|c| !c.is_empty());
        if self.chunks.is_empty() {
            self.chunks.push(String::new());
        } else if start_ci < self.chunks.len() {
            self.rebalance_chunk(start_ci);
        }
        self.reindex();
        self.version = self.version.saturating_add(1);
        self.dirty = true;
        removed
    }

    /// Replaces `[start..end)` with `replacement` and returns the previous text.
    pub fn replace(&mut self, start: usize, end: usize, replacement: &str) -> String {
        let removed = self.delete(start, end);
        self.insert(start, replacement);
        removed
    }

    /// Returns the character immediately before `byte_idx`, along with its start byte offset.
    pub fn prev_char_boundary(&self, byte_idx: usize) -> usize {
        let pos = self.clamp_char_boundary(byte_idx);
        if pos == 0 {
            return 0;
        }
        let (mut ci, mut local) = self.locate_chunk(pos);
        if local == 0 {
            ci = ci.saturating_sub(1);
            local = self.chunks[ci].len();
        }
        let chunk = &self.chunks[ci];
        let prev_local = chunk[..local]
            .char_indices()
            .next_back()
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        self.chunk_offsets[ci] + prev_local
    }

    /// Returns the byte offset immediately after the character at `byte_idx`.
    pub fn next_char_boundary(&self, byte_idx: usize) -> usize {
        let pos = self.clamp_char_boundary(byte_idx);
        if pos >= self.total_bytes {
            return self.total_bytes;
        }
        let (mut ci, mut local) = self.locate_chunk(pos);
        while ci < self.chunks.len() && local >= self.chunks[ci].len() {
            ci += 1;
            local = 0;
        }
        if ci >= self.chunks.len() {
            return self.total_bytes;
        }
        let chunk = &self.chunks[ci];
        let step = chunk[local..].chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        self.chunk_offsets[ci] + local + step
    }

    fn rebuild_from_str(&mut self, text: &str) {
        self.chunks.clear();
        if text.is_empty() {
            self.chunks.push(String::new());
        } else {
            let mut cursor = 0usize;
            while cursor < text.len() {
                let mut end = (cursor + CHUNK_TARGET).min(text.len());
                while end < text.len() && !text.is_char_boundary(end) {
                    end += 1;
                }
                self.chunks.push(text[cursor..end].to_string());
                cursor = end;
            }
        }
        self.reindex();
    }

    fn rebalance_chunk(&mut self, idx: usize) {
        if self.chunks[idx].len() <= CHUNK_TARGET * 2 {
            return;
        }
        let big = std::mem::take(&mut self.chunks[idx]);
        let mut pieces = Vec::new();
        let mut cursor = 0usize;
        while cursor < big.len() {
            let mut end = (cursor + CHUNK_TARGET).min(big.len());
            while end < big.len() && !big.is_char_boundary(end) {
                end += 1;
            }
            pieces.push(big[cursor..end].to_string());
            cursor = end;
        }
        self.chunks.splice(idx..=idx, pieces);
    }

    fn reindex(&mut self) {
        self.chunk_offsets.clear();
        self.line_starts.clear();
        self.line_starts.push(0);
        let mut offset = 0usize;
        for chunk in &self.chunks {
            self.chunk_offsets.push(offset);
            for (i, b) in chunk.bytes().enumerate() {
                if b == b'\n' {
                    self.line_starts.push(offset + i + 1);
                }
            }
            offset += chunk.len();
        }
        self.total_bytes = offset;
    }

    fn locate_chunk(&self, byte_idx: usize) -> (usize, usize) {
        if self.chunks.is_empty() {
            return (0, 0);
        }
        let ci = match self.chunk_offsets.binary_search(&byte_idx) {
            Ok(i) => i,
            Err(insert_pos) => insert_pos.saturating_sub(1),
        };
        let ci = ci.min(self.chunks.len() - 1);
        (ci, byte_idx.saturating_sub(self.chunk_offsets[ci]))
    }
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new()
    }
}
