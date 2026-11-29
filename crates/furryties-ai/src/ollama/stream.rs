//! Incremental HTTP/1.1 `Transfer-Encoding: chunked` decoder and NDJSON streaming
//! line parser converting Ollama chat/generate frames into [`AiStreamChunkPayload`].

use crate::ollama::types::{OllamaChatChunk, OllamaGenerateChunk};
use anyhow::{anyhow, Result};
use furryties_ipc::app_types::AiStreamChunkPayload;
use uuid::Uuid;

/// Incremental HTTP/1.1 chunked transfer-encoding decoder resilient to arbitrary TCP framing.
#[derive(Debug, Default)]
pub struct ChunkedDecoder {
    buf: Vec<u8>,
    state: ChunkState,
    finished: bool,
}

#[derive(Debug, Default)]
enum ChunkState {
    #[default]
    ReadingSize,
    ReadingData(usize),
    ReadingCrlf,
}

impl ChunkedDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Feeds raw bytes from the HTTP body and returns newly decoded payload bytes.
    pub fn push(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        if self.finished {
            return Ok(Vec::new());
        }
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();

        loop {
            match self.state {
                ChunkState::ReadingSize => {
                    let Some(pos) = find_crlf(&self.buf) else {
                        break;
                    };
                    let size_line = String::from_utf8_lossy(&self.buf[..pos]).to_string();
                    self.buf.drain(..pos + 2);
                    // Strip optional chunk extensions (`;ext=val`)
                    let hex_part = size_line.split(';').next().unwrap_or("").trim();
                    let chunk_len = usize::from_str_radix(hex_part, 16)
                        .map_err(|_| anyhow!("invalid HTTP chunk size '{hex_part}'"))?;
                    if chunk_len == 0 {
                        self.finished = true;
                        break;
                    }
                    self.state = ChunkState::ReadingData(chunk_len);
                }
                ChunkState::ReadingData(remaining) => {
                    if self.buf.is_empty() {
                        break;
                    }
                    let take = remaining.min(self.buf.len());
                    out.extend_from_slice(&self.buf[..take]);
                    self.buf.drain(..take);
                    let left = remaining - take;
                    if left == 0 {
                        self.state = ChunkState::ReadingCrlf;
                    } else {
                        self.state = ChunkState::ReadingData(left);
                    }
                }
                ChunkState::ReadingCrlf => {
                    if self.buf.len() < 2 {
                        break;
                    }
                    if &self.buf[..2] != b"\r\n" {
                        return Err(anyhow!("malformed chunked stream: missing trailing CRLF"));
                    }
                    self.buf.drain(..2);
                    self.state = ChunkState::ReadingSize;
                }
            }
        }

        Ok(out)
    }
}

fn find_crlf(haystack: &[u8]) -> Option<usize> {
    haystack.windows(2).position(|w| w == b"\r\n")
}

/// Incremental NDJSON parser turning raw UTF-8 stream slices into [`AiStreamChunkPayload`] frames.
#[derive(Debug)]
pub struct NdjsonStreamParser {
    session_id: Uuid,
    default_model: String,
    sequence: u64,
    line_buf: Vec<u8>,
}

impl NdjsonStreamParser {
    pub fn new(session_id: Uuid, default_model: impl Into<String>) -> Self {
        Self {
            session_id,
            default_model: default_model.into(),
            sequence: 0,
            line_buf: Vec::new(),
        }
    }

    /// Feeds bytes from `/api/chat` NDJSON stream and emits decoded IPC chunk payloads.
    pub fn push_chat_bytes(&mut self, bytes: &[u8]) -> Result<Vec<AiStreamChunkPayload>> {
        self.line_buf.extend_from_slice(bytes);
        let mut emitted = Vec::new();
        while let Some(pos) = self.line_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = self.line_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw_line).trim().to_string();
            if line.is_empty() {
                continue;
            }
            let chunk: OllamaChatChunk = serde_json::from_str(&line)
                .map_err(|e| anyhow!("invalid Ollama chat NDJSON line: {e}"))?;
            self.sequence += 1;
            let model = if chunk.model.is_empty() {
                self.default_model.clone()
            } else {
                chunk.model.clone()
            };
            let delta = chunk
                .message
                .as_ref()
                .map(|m| m.content.clone())
                .unwrap_or_default();
            emitted.push(AiStreamChunkPayload {
                session_id: self.session_id,
                sequence: self.sequence,
                model,
                delta,
                done: chunk.done,
                tokens_per_sec: chunk.tokens_per_sec(),
                tool_call: None,
                error: chunk.error,
            });
        }
        Ok(emitted)
    }

    /// Feeds bytes from `/api/generate` NDJSON stream and emits decoded IPC chunk payloads.
    pub fn push_generate_bytes(&mut self, bytes: &[u8]) -> Result<Vec<AiStreamChunkPayload>> {
        self.line_buf.extend_from_slice(bytes);
        let mut emitted = Vec::new();
        while let Some(pos) = self.line_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = self.line_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw_line).trim().to_string();
            if line.is_empty() {
                continue;
            }
            let chunk: OllamaGenerateChunk = serde_json::from_str(&line)
                .map_err(|e| anyhow!("invalid Ollama generate NDJSON line: {e}"))?;
            self.sequence += 1;
            let model = if chunk.model.is_empty() {
                self.default_model.clone()
            } else {
                chunk.model.clone()
            };
            emitted.push(AiStreamChunkPayload {
                session_id: self.session_id,
                sequence: self.sequence,
                model,
                delta: chunk.response.clone(),
                done: chunk.done,
                tokens_per_sec: chunk.tokens_per_sec(),
                tool_call: None,
                error: chunk.error,
            });
        }
        Ok(emitted)
    }

    /// Flushes any trailing unterminated NDJSON line at EOF.
    pub fn finish_chat(&mut self) -> Result<Vec<AiStreamChunkPayload>> {
        if self.line_buf.iter().all(|b| b.is_ascii_whitespace()) {
            self.line_buf.clear();
            return Ok(Vec::new());
        }
        self.line_buf.push(b'\n');
        self.push_chat_bytes(&[])
    }
}
