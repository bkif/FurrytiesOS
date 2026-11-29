//! Streaming chunk reassembly, request batch execution, and wire frame
//! inspection diagnostics for FurrytiesOS IPC.

use crate::app_types::AiStreamChunkPayload;
use crate::codec::{crc32_ieee, encode_frame_with_options, FrameOptions};
use crate::protocol::{Envelope, Request, Response};
use crate::server::RequestHandler;
use crate::Result;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Reassembles out-of-order or chunked `AiStreamChunkPayload` streams per session,
/// detecting missing sequences, tracking tokens/sec, and enforcing session TTLs.
#[derive(Debug)]
pub struct AiStreamAssembler {
    sessions: HashMap<Uuid, SessionStreamState>,
    max_sessions: usize,
    session_ttl: Duration,
}

#[derive(Debug)]
struct SessionStreamState {
    model: String,
    next_expected_seq: u64,
    pending: BTreeMap<u64, AiStreamChunkPayload>,
    assembled: String,
    tool_calls: Vec<String>,
    done: bool,
    error: Option<String>,
    last_tokens_per_sec: Option<f32>,
    started_at: Instant,
    updated_at: Instant,
}

/// Snapshot of an assembled AI streaming session.
#[derive(Debug, Clone, PartialEq)]
pub struct AssembledStreamView {
    pub session_id: Uuid,
    pub model: String,
    pub content: String,
    pub tool_calls: Vec<String>,
    pub done: bool,
    pub error: Option<String>,
    pub buffered_out_of_order: usize,
    pub tokens_per_sec: Option<f32>,
    pub elapsed_ms: u64,
}

impl AiStreamAssembler {
    pub fn new(max_sessions: usize, session_ttl: Duration) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions: max_sessions.max(4),
            session_ttl,
        }
    }

    /// Ingests a chunk, draining any contiguous buffered chunks in sequence order.
    /// Returns the newly contiguous text delta appended during this call.
    pub fn push_chunk(&mut self, chunk: AiStreamChunkPayload) -> String {
        let now = Instant::now();
        self.evict_stale(now);

        if !self.sessions.contains_key(&chunk.session_id) && self.sessions.len() >= self.max_sessions {
            if let Some((&oldest_id, _)) = self
                .sessions
                .iter()
                .min_by_key(|(_, s)| s.updated_at)
            {
                self.sessions.remove(&oldest_id);
            }
        }

        let state = self
            .sessions
            .entry(chunk.session_id)
            .or_insert_with(|| SessionStreamState {
                model: chunk.model.clone(),
                next_expected_seq: 0,
                pending: BTreeMap::new(),
                assembled: String::new(),
                tool_calls: Vec::new(),
                done: false,
                error: None,
                last_tokens_per_sec: None,
                started_at: now,
                updated_at: now,
            });

        state.updated_at = now;
        if chunk.sequence < state.next_expected_seq {
            // Duplicate / retransmitted chunk; ignore idempotently.
            return String::new();
        }
        state.pending.insert(chunk.sequence, chunk);

        let mut appended = String::new();
        while let Some(next) = state.pending.remove(&state.next_expected_seq) {
            if !next.delta.is_empty() {
                state.assembled.push_str(&next.delta);
                appended.push_str(&next.delta);
            }
            if let Some(tc) = next.tool_call {
                state.tool_calls.push(tc);
            }
            if let Some(tps) = next.tokens_per_sec {
                state.last_tokens_per_sec = Some(tps);
            }
            if let Some(err) = next.error {
                state.error = Some(err);
            }
            if next.done {
                state.done = true;
            }
            state.next_expected_seq += 1;
        }
        appended
    }

    pub fn view(&self, session_id: Uuid) -> Option<AssembledStreamView> {
        let s = self.sessions.get(&session_id)?;
        Some(AssembledStreamView {
            session_id,
            model: s.model.clone(),
            content: s.assembled.clone(),
            tool_calls: s.tool_calls.clone(),
            done: s.done,
            error: s.error.clone(),
            buffered_out_of_order: s.pending.len(),
            tokens_per_sec: s.last_tokens_per_sec,
            elapsed_ms: s.started_at.elapsed().as_millis() as u64,
        })
    }

    pub fn remove(&mut self, session_id: Uuid) -> Option<AssembledStreamView> {
        let v = self.view(session_id);
        self.sessions.remove(&session_id);
        v
    }

    pub fn evict_stale(&mut self, now: Instant) -> usize {
        let ttl = self.session_ttl;
        let before = self.sessions.len();
        self.sessions
            .retain(|_, s| now.saturating_duration_since(s.updated_at) < ttl);
        before - self.sessions.len()
    }

    pub fn active_sessions(&self) -> usize {
        self.sessions.len()
    }
}

impl Default for AiStreamAssembler {
    fn default() -> Self {
        Self::new(64, Duration::from_secs(300))
    }
}

/// Executes a batch of [`Request`]s against a [`RequestHandler`] either sequentially
/// (preserving mutation ordering) or concurrently for read-only fan-out.
pub struct BatchExecutor;

/// Outcome of a batch execution run.
#[derive(Debug, Clone)]
pub struct BatchReport {
    pub responses: Vec<Response>,
    pub elapsed: Duration,
    pub error_count: usize,
}

impl BatchExecutor {
    /// Executes requests strictly in order, optionally stopping on first error.
    pub async fn execute_sequential<H: RequestHandler>(
        handler: &H,
        requests: Vec<Request>,
        fail_fast: bool,
    ) -> BatchReport {
        let started = Instant::now();
        let mut responses = Vec::with_capacity(requests.len());
        let mut error_count = 0usize;

        for req in requests {
            let resp = handler.handle(req).await;
            let is_err = resp.is_error();
            if is_err {
                error_count += 1;
            }
            responses.push(resp);
            if is_err && fail_fast {
                break;
            }
        }

        BatchReport {
            responses,
            elapsed: started.elapsed(),
            error_count,
        }
    }

    /// Executes independent requests concurrently while preserving input order.
    pub async fn execute_concurrent<H: RequestHandler>(
        handler: std::sync::Arc<H>,
        requests: Vec<Request>,
    ) -> BatchReport {
        let started = Instant::now();
        let mut handles = Vec::with_capacity(requests.len());
        for req in requests {
            let h = std::sync::Arc::clone(&handler);
            handles.push(tokio::spawn(async move { h.handle(req).await }));
        }

        let mut responses = Vec::with_capacity(handles.len());
        let mut error_count = 0usize;
        for handle in handles {
            let resp = handle
                .await
                .unwrap_or_else(|e| Response::Error(format!("task join error: {e}")));
            if resp.is_error() {
                error_count += 1;
            }
            responses.push(resp);
        }

        BatchReport {
            responses,
            elapsed: started.elapsed(),
            error_count,
        }
    }
}

/// Decoded wire-frame metadata summary for protocol debugging and packet capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameInspection {
    pub total_wire_bytes: usize,
    pub declared_body_len: usize,
    pub tag_byte: u8,
    pub is_json: bool,
    pub is_bincode: bool,
    pub is_compressed: bool,
    pub has_crc32: bool,
    pub crc32_valid: Option<bool>,
}

/// Inspects raw wire frame bytes without deserializing the full payload.
pub fn inspect_wire_frame(raw: &[u8]) -> Option<FrameInspection> {
    if raw.len() < 5 {
        return None;
    }
    let declared_body_len = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let tag_byte = raw[4];
    let is_json = (tag_byte & 0x0F) == 0x01;
    let is_bincode = (tag_byte & 0x0F) == 0x02;
    let is_compressed = (tag_byte & 0x10) != 0;
    let has_crc32 = (tag_byte & 0x20) != 0;

    let crc32_valid = if has_crc32 && raw.len() == 4 + declared_body_len && declared_body_len >= 5 {
        let body = &raw[4..];
        let split = body.len() - 4;
        let expected = u32::from_be_bytes([
            body[split],
            body[split + 1],
            body[split + 2],
            body[split + 3],
        ]);
        Some(crc32_ieee(&body[..split]) == expected)
    } else if has_crc32 {
        Some(false)
    } else {
        None
    };

    Some(FrameInspection {
        total_wire_bytes: raw.len(),
        declared_body_len,
        tag_byte,
        is_json,
        is_bincode,
        is_compressed,
        has_crc32,
        crc32_valid,
    })
}

/// Measures serialized wire overhead for an envelope across encoding options.
pub fn measure_wire_footprint(envelope: &Envelope, options: FrameOptions) -> Result<FrameInspection> {
    let raw = encode_frame_with_options(envelope, options, None)?;
    inspect_wire_frame(&raw).ok_or_else(|| crate::IpcError::FrameCorrupted("empty frame".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_stream_assembler_reorders_out_of_order_chunks_and_deduplicates() {
        let mut asm = AiStreamAssembler::default();
        let sid = Uuid::new_v4();
        let mk = |seq: u64, delta: &str, done: bool| AiStreamChunkPayload {
            session_id: sid,
            sequence: seq,
            model: "qwen2.5".into(),
            delta: delta.into(),
            done,
            tokens_per_sec: Some(42.0),
            tool_call: None,
            error: None,
        };

        assert_eq!(asm.push_chunk(mk(2, "world!", true)), "");
        assert_eq!(asm.view(sid).unwrap().buffered_out_of_order, 1);
        assert_eq!(asm.push_chunk(mk(0, "Hello, ", false)), "Hello, ");
        assert_eq!(asm.push_chunk(mk(1, "Furryties ", false)), "Furryties world!");
        // Duplicate sequence is ignored.
        assert_eq!(asm.push_chunk(mk(1, "DUP", false)), "");

        let view = asm.view(sid).unwrap();
        assert_eq!(view.content, "Hello, Furryties world!");
        assert!(view.done);
        assert_eq!(view.buffered_out_of_order, 0);
    }

    #[tokio::test]
    async fn batch_executor_sequential_and_concurrent() {
        let handler = std::sync::Arc::new(|req: Request| async move {
            match req {
                Request::Ping => Response::Pong { uptime_secs: 1 },
                Request::GetStatus => Response::Error("not ready".into()),
                _ => Response::Ok,
            }
        });

        let seq = BatchExecutor::execute_sequential(
            handler.as_ref(),
            vec![Request::Ping, Request::GetStatus, Request::Ping],
            true,
        )
        .await;
        assert_eq!(seq.responses.len(), 2);
        assert_eq!(seq.error_count, 1);

        let conc = BatchExecutor::execute_concurrent(
            handler,
            vec![Request::Ping, Request::GetWorkspaces, Request::GetStatus],
        )
        .await;
        assert_eq!(conc.responses.len(), 3);
        assert_eq!(conc.error_count, 1);
    }
}
