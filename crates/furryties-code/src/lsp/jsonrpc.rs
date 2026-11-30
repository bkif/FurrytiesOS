//! Incremental JSON-RPC 2.0 `Content-Length` wire framing codec & in-flight
//! request correlator for `furryties-code` LSP servers (`rust-analyzer`,
//! `typescript-language-server`, `pyright`, `clangd`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Upper bound on a single JSON-RPC LSP payload (32 MiB) preventing OOM from malformed headers.
pub const MAX_LSP_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Structured JSON-RPC 2.0 wire packet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RpcPacket {
    Request {
        id: u64,
        method: String,
        params: Value,
    },
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<RpcErrorObject>,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// JSON-RPC 2.0 error object returned in failed responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcErrorObject {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

/// Encodes an [`RpcPacket`] into an LSP `Content-Length: N\r\n\r\n<json>` wire frame.
pub fn encode_rpc_frame(packet: &RpcPacket) -> Result<Vec<u8>> {
    let body = match packet {
        RpcPacket::Request { id, method, params } => json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }),
        RpcPacket::Response { id, result, error } => {
            if let Some(err) = error {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": err,
                })
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result.clone().unwrap_or(Value::Null),
                })
            }
        }
        RpcPacket::Notification { method, params } => json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }),
    };
    let payload = serde_json::to_vec(&body).context("failed to serialize JSON-RPC body")?;
    let header = format!("Content-Length: {}\r\n\r\n", payload.len());
    let mut frame = Vec::with_capacity(header.len() + payload.len());
    frame.extend_from_slice(header.as_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Incremental streaming decoder accepting arbitrary chunk sizes from stdio/TCP pipes.
#[derive(Debug, Default)]
pub struct JsonRpcStreamDecoder {
    buffer: Vec<u8>,
}

impl JsonRpcStreamDecoder {
    pub fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) {
        self.buffer.extend_from_slice(chunk);
    }

    pub fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    /// Extracts the next complete [`RpcPacket`] if header and full body have arrived.
    pub fn try_decode_next(&mut self) -> Result<Option<RpcPacket>> {
        let Some(header_end) = find_header_terminator(&self.buffer) else {
            return Ok(None);
        };
        let header_str = std::str::from_utf8(&self.buffer[..header_end])
            .context("LSP header contains invalid UTF-8")?;
        let content_len = parse_content_length(header_str)?;
        if content_len > MAX_LSP_MESSAGE_BYTES {
            anyhow::bail!(
                "LSP payload length {content_len} exceeds limit {MAX_LSP_MESSAGE_BYTES}"
            );
        }

        let body_start = header_end + 4;
        let frame_end = body_start + content_len;
        if self.buffer.len() < frame_end {
            return Ok(None);
        }

        let body_bytes = &self.buffer[body_start..frame_end];
        let val: Value = serde_json::from_slice(body_bytes)
            .context("failed to parse JSON-RPC frame payload")?;
        self.buffer.drain(..frame_end);

        parse_rpc_value(val).map(Some)
    }

    /// Decodes every complete packet currently buffered.
    pub fn decode_all_ready(&mut self) -> Result<Vec<RpcPacket>> {
        let mut out = Vec::new();
        while let Some(pkt) = self.try_decode_next()? {
            out.push(pkt);
        }
        Ok(out)
    }
}

/// Tracks pending outbound JSON-RPC requests and detects timed-out language server calls.
#[derive(Debug)]
pub struct PendingRequestTracker {
    next_id: u64,
    in_flight: HashMap<u64, PendingRpcMeta>,
}

#[derive(Debug, Clone)]
pub struct PendingRpcMeta {
    pub id: u64,
    pub method: String,
    pub sent_at: Instant,
}

impl Default for PendingRequestTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PendingRequestTracker {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            in_flight: HashMap::new(),
        }
    }

    /// Allocates a monotonically increasing request ID and builds an encoded request packet.
    pub fn create_request(&mut self, method: impl Into<String>, params: Value) -> RpcPacket {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let method_s = method.into();
        self.in_flight.insert(
            id,
            PendingRpcMeta {
                id,
                method: method_s.clone(),
                sent_at: Instant::now(),
            },
        );
        RpcPacket::Request {
            id,
            method: method_s,
            params,
        }
    }

    /// Completes an in-flight request when a matching response ID arrives.
    pub fn complete(&mut self, id: u64) -> Option<(PendingRpcMeta, Duration)> {
        let meta = self.in_flight.remove(&id)?;
        let elapsed = meta.sent_at.elapsed();
        Some((meta, elapsed))
    }

    /// Removes and returns all pending requests older than `max_age`.
    pub fn evict_timed_out(&mut self, max_age: Duration) -> Vec<PendingRpcMeta> {
        let now = Instant::now();
        let expired_ids: Vec<u64> = self
            .in_flight
            .iter()
            .filter(|(_, m)| now.duration_since(m.sent_at) >= max_age)
            .map(|(&id, _)| id)
            .collect();
        expired_ids
            .into_iter()
            .filter_map(|id| self.in_flight.remove(&id))
            .collect()
    }

    pub fn pending_count(&self) -> usize {
        self.in_flight.len()
    }
}

fn find_header_terminator(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_content_length(header: &str) -> Result<usize> {
    for line in header.split("\r\n") {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                return v
                    .trim()
                    .parse::<usize>()
                    .with_context(|| format!("invalid Content-Length value `{}`", v.trim()));
            }
        }
    }
    anyhow::bail!("LSP frame header missing Content-Length")
}

fn parse_rpc_value(val: Value) -> Result<RpcPacket> {
    let obj = val
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("JSON-RPC message must be a JSON object"))?;

    let id = obj.get("id").and_then(Value::as_u64);
    let method = obj.get("method").and_then(Value::as_str).map(ToString::to_string);

    match (id, method) {
        (Some(id), Some(method)) => Ok(RpcPacket::Request {
            id,
            method,
            params: obj.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(method)) => Ok(RpcPacket::Notification {
            method,
            params: obj.get("params").cloned().unwrap_or(Value::Null),
        }),
        (Some(id), None) => {
            let error = obj
                .get("error")
                .map(|e| serde_json::from_value::<RpcErrorObject>(e.clone()))
                .transpose()
                .context("malformed JSON-RPC error object")?;
            let result = obj.get("result").cloned();
            Ok(RpcPacket::Response { id, result, error })
        }
        (None, None) => anyhow::bail!("JSON-RPC object missing both `id` and `method`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_decoder_handles_fragmented_and_coalesced_frames() {
        let mut tracker = PendingRequestTracker::new();
        let req = tracker.create_request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": "file:///main.rs" }, "position": { "line": 4, "character": 8 } }),
        );
        let notif = RpcPacket::Notification {
            method: "textDocument/publishDiagnostics".into(),
            params: json!({ "uri": "file:///main.rs", "diagnostics": [] }),
        };

        let mut wire = encode_rpc_frame(&req).unwrap();
        wire.extend_from_slice(&encode_rpc_frame(&notif).unwrap());

        let mut dec = JsonRpcStreamDecoder::new();
        let mut decoded = Vec::new();
        // Feed 7 bytes at a time to stress header & body boundary reassembly
        for chunk in wire.chunks(7) {
            dec.push_bytes(chunk);
            decoded.extend(dec.decode_all_ready().unwrap());
        }

        assert_eq!(decoded, vec![req, notif]);
        assert_eq!(dec.buffered_len(), 0);
        assert_eq!(tracker.pending_count(), 1);
        let (meta, _) = tracker.complete(1).unwrap();
        assert_eq!(meta.method, "textDocument/completion");
        assert_eq!(tracker.pending_count(), 0);
    }

    #[test]
    fn rejects_oversized_content_length_headers() {
        let mut dec = JsonRpcStreamDecoder::new();
        dec.push_bytes(b"Content-Length: 999999999\r\n\r\n{}");
        assert!(dec.try_decode_next().is_err());
    }
}
