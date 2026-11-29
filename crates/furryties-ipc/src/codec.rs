//! Length-prefixed framing codec supporting JSON and Bincode wire formats,
//! optional IEEE 802.3 CRC32 integrity verification, fast LZ-RLE payload
//! compression, and zero-copy incremental `BytesMut` streaming decoding.
//!
//! ## Wire Layout
//! - Legacy / compact header (v1 compatible):
//!   `[u32 BE payload_len][u8 tag_and_flags][payload bytes...]`
//!   where lower nibble of `tag_and_flags` is the format (`0x01` JSON, `0x02` Bincode)
//!   and upper nibble carries optional feature bits:
//!   - `0x10` (`FLAG_COMPRESSED`): payload is compressed with Furryties LZ-RLE
//!   - `0x20` (`FLAG_CRC32`): trailing 4 bytes of payload hold big-endian CRC32
//!     computed over `[tag_and_flags, encoded_payload...]`

use crate::protocol::{Envelope, WireFormat};
use crate::{IpcError, Result, MAX_FRAME_SIZE, PROTOCOL_VERSION};
use bytes::{Buf, BufMut, BytesMut};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const FORMAT_MASK: u8 = 0x0F;
const FORMAT_JSON: u8 = 0x01;
const FORMAT_BINCODE: u8 = 0x02;

const FLAG_COMPRESSED: u8 = 0x10;
const FLAG_CRC32: u8 = 0x20;

/// Minimum serialized payload size (bytes) before compression is attempted.
pub const DEFAULT_COMPRESSION_THRESHOLD: usize = 512;

/// Maximum decompressed frame size permitted to defend against zip-bomb frames.
pub const MAX_DECOMPRESSED_SIZE: usize = MAX_FRAME_SIZE;

/// Feature flags controlling frame encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameOptions {
    pub format: WireFormat,
    pub enable_crc32: bool,
    pub enable_compression: bool,
    pub compression_threshold: usize,
}

impl Default for FrameOptions {
    fn default() -> Self {
        Self {
            format: WireFormat::Json,
            enable_crc32: true,
            enable_compression: true,
            compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        }
    }
}

impl FrameOptions {
    pub fn legacy(format: WireFormat) -> Self {
        Self {
            format,
            enable_crc32: false,
            enable_compression: false,
            compression_threshold: usize::MAX,
        }
    }

    pub fn hardened(format: WireFormat) -> Self {
        Self {
            format,
            enable_crc32: true,
            enable_compression: true,
            compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
        }
    }
}

/// Runtime codec statistics for diagnostics and stress benchmarks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodecStats {
    pub frames_encoded: u64,
    pub frames_decoded: u64,
    pub raw_bytes_in: u64,
    pub wire_bytes_out: u64,
    pub compressed_frames: u64,
    pub crc_verified_frames: u64,
    pub crc_failures: u64,
}

impl CodecStats {
    pub fn compression_ratio(&self) -> f64 {
        if self.raw_bytes_in == 0 {
            1.0
        } else {
            self.wire_bytes_out as f64 / self.raw_bytes_in as f64
        }
    }
}

/// Precomputed IEEE 802.3 CRC32 lookup table (polynomial `0xEDB88320`).
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// Computes the standard IEEE 802.3 CRC32 checksum of `data`.
pub fn crc32_ieee(data: &[u8]) -> u32 {
    crc32_update(0xFFFF_FFFF, data) ^ 0xFFFF_FFFF
}

/// Incremental CRC32 update step.
pub fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        let idx = ((crc ^ byte as u32) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    crc
}

/// Fast self-contained LZ77 + RLE compressor for IPC payloads.
///
/// Format:
/// - `[u32 BE uncompressed_len]`
/// - Sequence of tokens:
///   - `0x00..=0x7F` (`tag`): literal run of `(tag + 1)` raw bytes (`1..=128`)
///   - `0x80..=0xBF` (`tag`): RLE repeat of single byte `b`, count `((tag & 0x3F) + 3)` (`3..=66`)
///   - `0xC0..=0xFF` (`tag`): LZ backreference, length `((tag & 0x3F) + 4)` (`4..=67`),
///     followed by `[u16 BE distance]` (`1..=4095`).
pub fn compress_lz_rle(input: &[u8]) -> Result<Vec<u8>> {
    if input.len() > MAX_DECOMPRESSED_SIZE {
        return Err(IpcError::FrameTooLarge {
            size: input.len(),
            max: MAX_DECOMPRESSED_SIZE,
        });
    }

    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    out.extend_from_slice(&(input.len() as u32).to_be_bytes());

    let mut pos = 0usize;
    let len = input.len();
    let mut lit_start = 0usize;

    let flush_literals = |out: &mut Vec<u8>, src: &[u8], start: usize, end: usize| {
        let mut cur = start;
        while cur < end {
            let chunk = (end - cur).min(128);
            out.push((chunk - 1) as u8);
            out.extend_from_slice(&src[cur..cur + chunk]);
            cur += chunk;
        }
    };

    while pos < len {
        // 1. Check for RLE run of identical bytes (3..=66).
        let b = input[pos];
        let mut rle_len = 1usize;
        while pos + rle_len < len && rle_len < 66 && input[pos + rle_len] == b {
            rle_len += 1;
        }
        if rle_len >= 4 {
            flush_literals(&mut out, input, lit_start, pos);
            out.push(0x80 | ((rle_len - 3) as u8));
            out.push(b);
            pos += rle_len;
            lit_start = pos;
            continue;
        }

        // 2. Check for LZ77 sliding-window match within last 2048 bytes.
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 4 <= len {
            let window_start = pos.saturating_sub(2048);
            let max_match = (len - pos).min(67);
            let mut candidate = pos;
            let mut probes = 0usize;
            while candidate > window_start && probes < 96 {
                candidate -= 1;
                if input[candidate] == input[pos]
                    && input[candidate + 1] == input[pos + 1]
                    && input[candidate + 2] == input[pos + 2]
                    && input[candidate + 3] == input[pos + 3]
                {
                    let mut mlen = 4usize;
                    while mlen < max_match && input[candidate + mlen] == input[pos + mlen] {
                        mlen += 1;
                    }
                    if mlen > best_len {
                        best_len = mlen;
                        best_dist = pos - candidate;
                        if best_len == max_match {
                            break;
                        }
                    }
                    probes += 1;
                }
            }
        }

        if best_len >= 5 && best_dist <= 4095 {
            flush_literals(&mut out, input, lit_start, pos);
            out.push(0xC0 | ((best_len - 4) as u8));
            out.extend_from_slice(&(best_dist as u16).to_be_bytes());
            pos += best_len;
            lit_start = pos;
        } else {
            pos += 1;
        }
    }

    flush_literals(&mut out, input, lit_start, len);
    Ok(out)
}

/// Decompresses a payload produced by [`compress_lz_rle`], enforcing strict bounds.
pub fn decompress_lz_rle(input: &[u8]) -> Result<Vec<u8>> {
    if input.len() < 4 {
        return Err(IpcError::CompressionError(
            "compressed payload shorter than 4-byte length header".into(),
        ));
    }
    let expected_len = u32::from_be_bytes([input[0], input[1], input[2], input[3]]) as usize;
    if expected_len > MAX_DECOMPRESSED_SIZE {
        return Err(IpcError::FrameTooLarge {
            size: expected_len,
            max: MAX_DECOMPRESSED_SIZE,
        });
    }

    let mut out = Vec::with_capacity(expected_len.min(1024 * 1024));
    let mut pos = 4usize;

    while pos < input.len() {
        let tag = input[pos];
        pos += 1;
        if tag < 0x80 {
            let count = (tag as usize) + 1;
            if pos + count > input.len() {
                return Err(IpcError::CompressionError(
                    "truncated literal run in compressed frame".into(),
                ));
            }
            if out.len() + count > expected_len {
                return Err(IpcError::CompressionError(
                    "decompressed literal overflows declared length".into(),
                ));
            }
            out.extend_from_slice(&input[pos..pos + count]);
            pos += count;
        } else if tag < 0xC0 {
            let count = ((tag & 0x3F) as usize) + 3;
            if pos >= input.len() {
                return Err(IpcError::CompressionError(
                    "truncated RLE token in compressed frame".into(),
                ));
            }
            let val = input[pos];
            pos += 1;
            if out.len() + count > expected_len {
                return Err(IpcError::CompressionError(
                    "decompressed RLE run overflows declared length".into(),
                ));
            }
            out.resize(out.len() + count, val);
        } else {
            let count = ((tag & 0x3F) as usize) + 4;
            if pos + 2 > input.len() {
                return Err(IpcError::CompressionError(
                    "truncated LZ backreference distance".into(),
                ));
            }
            let dist = u16::from_be_bytes([input[pos], input[pos + 1]]) as usize;
            pos += 2;
            if dist == 0 || dist > out.len() {
                return Err(IpcError::CompressionError(format!(
                    "invalid LZ backreference distance {dist} at output offset {}",
                    out.len()
                )));
            }
            if out.len() + count > expected_len {
                return Err(IpcError::CompressionError(
                    "decompressed LZ match overflows declared length".into(),
                ));
            }
            let start = out.len() - dist;
            for i in 0..count {
                let byte = out[start + i];
                out.push(byte);
            }
        }
    }

    if out.len() != expected_len {
        return Err(IpcError::CompressionError(format!(
            "decompressed size mismatch: got {}, expected {expected_len}",
            out.len()
        )));
    }
    Ok(out)
}

/// Encodes an [`Envelope`] into a legacy v1-compatible framed byte buffer.
pub fn encode_frame(envelope: &Envelope, format: WireFormat) -> Result<Vec<u8>> {
    encode_frame_with_options(envelope, FrameOptions::legacy(format), None)
}

/// Encodes an [`Envelope`] with configurable CRC32 and LZ-RLE compression flags.
pub fn encode_frame_with_options(
    envelope: &Envelope,
    options: FrameOptions,
    stats: Option<&mut CodecStats>,
) -> Result<Vec<u8>> {
    let raw_payload = match options.format {
        WireFormat::Json => serde_json::to_vec(envelope)?,
        WireFormat::Bincode => bincode::serialize(envelope)?,
    };

    let raw_len = raw_payload.len();
    let mut tag = match options.format {
        WireFormat::Json => FORMAT_JSON,
        WireFormat::Bincode => FORMAT_BINCODE,
    };

    let mut body = raw_payload;
    let mut compressed_used = false;
    if options.enable_compression && body.len() >= options.compression_threshold {
        let candidate = compress_lz_rle(&body)?;
        // Only transmit compressed payload if it actually shrinks the wire size.
        if candidate.len() + 8 < body.len() {
            body = candidate;
            tag |= FLAG_COMPRESSED;
            compressed_used = true;
        }
    }

    if options.enable_crc32 {
        tag |= FLAG_CRC32;
    }

    let crc_bytes = if options.enable_crc32 { 4 } else { 0 };
    let total_len = 1 + body.len() + crc_bytes;
    if total_len > MAX_FRAME_SIZE {
        return Err(IpcError::FrameTooLarge {
            size: total_len,
            max: MAX_FRAME_SIZE,
        });
    }

    let mut frame = Vec::with_capacity(4 + total_len);
    frame.extend_from_slice(&(total_len as u32).to_be_bytes());
    frame.push(tag);
    frame.extend_from_slice(&body);

    if options.enable_crc32 {
        let crc = crc32_ieee(&frame[4..]);
        frame.extend_from_slice(&crc.to_be_bytes());
    }

    if let Some(s) = stats {
        s.frames_encoded += 1;
        s.raw_bytes_in += raw_len as u64;
        s.wire_bytes_out += frame.len() as u64;
        if compressed_used {
            s.compressed_frames += 1;
        }
    }

    Ok(frame)
}

/// Decodes a framed payload (excluding the 4-byte length prefix) into an [`Envelope`].
pub fn decode_payload(buf: &[u8]) -> Result<Envelope> {
    decode_payload_with_stats(buf, None)
}

/// Decodes a framed payload while optionally updating [`CodecStats`].
pub fn decode_payload_with_stats(buf: &[u8], mut stats: Option<&mut CodecStats>) -> Result<Envelope> {
    if buf.is_empty() {
        return Err(IpcError::UnexpectedEof);
    }

    let tag = buf[0];
    let format = match tag & FORMAT_MASK {
        FORMAT_JSON => WireFormat::Json,
        FORMAT_BINCODE => WireFormat::Bincode,
        other => {
            return Err(IpcError::FrameCorrupted(format!(
                "unknown wire format tag 0x{other:02x}"
            )))
        }
    };

    let has_compressed = (tag & FLAG_COMPRESSED) != 0;
    let has_crc32 = (tag & FLAG_CRC32) != 0;

    let payload_slice = if has_crc32 {
        if buf.len() < 5 {
            return Err(IpcError::FrameCorrupted(
                "CRC32-flagged frame shorter than 5 bytes".into(),
            ));
        }
        let split = buf.len() - 4;
        let expected_crc = u32::from_be_bytes([
            buf[split],
            buf[split + 1],
            buf[split + 2],
            buf[split + 3],
        ]);
        let actual_crc = crc32_ieee(&buf[..split]);
        if expected_crc != actual_crc {
            if let Some(s) = stats.as_deref_mut() {
                s.crc_failures += 1;
            }
            return Err(IpcError::ChecksumMismatch {
                expected: expected_crc,
                actual: actual_crc,
            });
        }
        if let Some(s) = stats.as_deref_mut() {
            s.crc_verified_frames += 1;
        }
        &buf[1..split]
    } else {
        &buf[1..]
    };

    let owned_decompressed;
    let decoded_bytes: &[u8] = if has_compressed {
        owned_decompressed = decompress_lz_rle(payload_slice)?;
        &owned_decompressed
    } else {
        payload_slice
    };

    let envelope: Envelope = match format {
        WireFormat::Json => serde_json::from_slice(decoded_bytes)?,
        WireFormat::Bincode => bincode::deserialize(decoded_bytes)?,
    };

    if envelope.version != PROTOCOL_VERSION {
        return Err(IpcError::UnsupportedVersion {
            found: envelope.version,
            expected: PROTOCOL_VERSION,
        });
    }

    if let Some(s) = stats {
        s.frames_decoded += 1;
    }

    Ok(envelope)
}

/// Zero-copy incremental streaming frame decoder backed by [`BytesMut`].
///
/// Handles arbitrary partial Unix/TCP socket reads, coalesced multi-frame buffers,
/// and protects against oversized frame DoS attacks before allocation.
#[derive(Debug)]
pub struct FrameDecoder {
    buf: BytesMut,
    max_frame_size: usize,
    stats: CodecStats,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::with_capacity(8192, MAX_FRAME_SIZE)
    }

    pub fn with_capacity(initial_capacity: usize, max_frame_size: usize) -> Self {
        Self {
            buf: BytesMut::with_capacity(initial_capacity),
            max_frame_size: max_frame_size.min(MAX_FRAME_SIZE),
            stats: CodecStats::default(),
        }
    }

    /// Feeds newly received bytes into the ring buffer.
    pub fn push_bytes(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    /// Returns mutable access to the internal buffer for direct `read_buf` calls.
    pub fn buffer_mut(&mut self) -> &mut BytesMut {
        &mut self.buf
    }

    /// Number of unparsed bytes currently buffered.
    pub fn buffered_len(&self) -> usize {
        self.buf.len()
    }

    /// Attempts to decode the next complete [`Envelope`] from the buffer.
    ///
    /// Returns:
    /// - `Ok(Some(env))` when a full frame was decoded and consumed
    /// - `Ok(None)` when more bytes are needed
    /// - `Err(err)` when the frame header/CRC/payload is invalid
    pub fn try_decode(&mut self) -> Result<Option<Envelope>> {
        if self.buf.len() < 4 {
            return Ok(None);
        }

        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        if len == 0 {
            self.buf.advance(4);
            return Err(IpcError::FrameCorrupted("zero-length frame header".into()));
        }
        if len > self.max_frame_size {
            self.buf.clear();
            return Err(IpcError::FrameTooLarge {
                size: len,
                max: self.max_frame_size,
            });
        }

        if self.buf.len() < 4 + len {
            // Reserve capacity upfront so subsequent reads avoid reallocating.
            let needed = (4 + len) - self.buf.len();
            self.buf.reserve(needed);
            return Ok(None);
        }

        self.buf.advance(4);
        let frame_body = self.buf.split_to(len);
        let env = decode_payload_with_stats(&frame_body, Some(&mut self.stats))?;
        Ok(Some(env))
    }

    /// Drains all complete frames currently buffered.
    pub fn decode_all(&mut self) -> Result<Vec<Envelope>> {
        let mut out = Vec::new();
        while let Some(env) = self.try_decode()? {
            out.push(env);
        }
        Ok(out)
    }

    /// Reads from an async stream until one complete [`Envelope`] is decoded.
    pub async fn read_next<R: AsyncRead + Unpin>(&mut self, reader: &mut R) -> Result<Envelope> {
        loop {
            if let Some(env) = self.try_decode()? {
                return Ok(env);
            }
            let n = reader.read_buf(&mut self.buf).await?;
            if n == 0 {
                return Err(IpcError::UnexpectedEof);
            }
        }
    }

    pub fn stats(&self) -> CodecStats {
        self.stats
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Reusable encoder maintaining [`FrameOptions`] and [`CodecStats`].
#[derive(Debug, Clone)]
pub struct FrameEncoder {
    options: FrameOptions,
    stats: CodecStats,
}

impl FrameEncoder {
    pub fn new(options: FrameOptions) -> Self {
        Self {
            options,
            stats: CodecStats::default(),
        }
    }

    pub fn encode_into(&mut self, envelope: &Envelope, dst: &mut BytesMut) -> Result<usize> {
        let bytes = encode_frame_with_options(envelope, self.options, Some(&mut self.stats))?;
        let n = bytes.len();
        dst.put_slice(&bytes);
        Ok(n)
    }

    pub fn encode(&mut self, envelope: &Envelope) -> Result<Vec<u8>> {
        encode_frame_with_options(envelope, self.options, Some(&mut self.stats))
    }

    pub fn options(&self) -> FrameOptions {
        self.options
    }

    pub fn stats(&self) -> CodecStats {
        self.stats
    }
}

/// Writes a framed [`Envelope`] to any async writer (v1 wire-compatible).
pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    envelope: &Envelope,
    format: WireFormat,
) -> Result<()> {
    let frame = encode_frame(envelope, format)?;
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

/// Writes a framed [`Envelope`] with explicit [`FrameOptions`].
pub async fn write_frame_with_options<W: AsyncWrite + Unpin>(
    writer: &mut W,
    envelope: &Envelope,
    options: FrameOptions,
) -> Result<usize> {
    let frame = encode_frame_with_options(envelope, options, None)?;
    let n = frame.len();
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(n)
}

/// Reads a framed [`Envelope`] from any async reader.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Envelope> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(IpcError::UnexpectedEof);
        }
        Err(e) => return Err(IpcError::Io(e)),
    }

    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 {
        return Err(IpcError::UnexpectedEof);
    }
    if len > MAX_FRAME_SIZE {
        return Err(IpcError::FrameTooLarge {
            size: len,
            max: MAX_FRAME_SIZE,
        });
    }

    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            IpcError::UnexpectedEof
        } else {
            IpcError::Io(e)
        }
    })?;

    decode_payload(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request};
    use crate::types::{NotificationPayload, PerformanceProfile};

    #[test]
    fn crc32_matches_standard_check_value() {
        // IEEE 802.3 CRC32 of ASCII "123456789" is 0xCBF43926.
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
    }

    #[test]
    fn lz_rle_compresses_and_roundtrips_repetitive_json() {
        let mut payload = Vec::new();
        for i in 0..64 {
            payload.extend_from_slice(
                format!(r#"{{"workspace":{i},"layout":"bsp","glass_blur":18.0,"active":true}},"#)
                    .as_bytes(),
            );
        }
        let compressed = compress_lz_rle(&payload).unwrap();
        assert!(
            compressed.len() < payload.len() / 2,
            "expected >50% compression, got {} vs {}",
            compressed.len(),
            payload.len()
        );
        let restored = decompress_lz_rle(&compressed).unwrap();
        assert_eq!(restored, payload);
    }

    #[test]
    fn lz_rle_roundtrips_random_incompressible_bytes() {
        let mut x: u64 = 0xDEAD_BEEF_CAFE_BABEu64;
        let mut data = Vec::with_capacity(2048);
        for _ in 0..2048 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            data.push((x & 0xFF) as u8);
        }
        let compressed = compress_lz_rle(&data).unwrap();
        let restored = decompress_lz_rle(&compressed).unwrap();
        assert_eq!(restored, data);
    }

    #[tokio::test]
    async fn roundtrip_json_and_bincode_legacy_and_hardened() {
        let env = Envelope::request(42, Request::SetProfile(PerformanceProfile::Gaming));

        for fmt in [WireFormat::Json, WireFormat::Bincode] {
            for opts in [FrameOptions::legacy(fmt), FrameOptions::hardened(fmt)] {
                let mut buf = Vec::new();
                write_frame_with_options(&mut buf, &env, opts).await.unwrap();
                let mut cursor = std::io::Cursor::new(buf);
                let decoded = read_frame(&mut cursor).await.unwrap();
                assert_eq!(decoded, env);
            }
        }
    }

    #[test]
    fn hardened_frame_detects_single_bit_flip_crc() {
        let env = Envelope::request(
            7,
            Request::PushNotification(NotificationPayload::new(
                "furryties-test",
                "Integrity",
                "A".repeat(1200),
            )),
        );
        let mut encoder = FrameEncoder::new(FrameOptions::hardened(WireFormat::Json));
        let mut frame = encoder.encode(&env).unwrap();
        assert!(encoder.stats().compressed_frames >= 1);

        // Flip one bit inside the compressed body
        let mid = frame.len() / 2;
        frame[mid] ^= 0x01;

        let mut decoder = FrameDecoder::new();
        decoder.push_bytes(&frame);
        let err = decoder.try_decode().unwrap_err();
        assert!(matches!(err, IpcError::ChecksumMismatch { .. }));
        assert_eq!(decoder.stats().crc_failures, 1);
    }

    #[test]
    fn incremental_decoder_handles_byte_by_byte_coalesced_stream() {
        let mut encoder = FrameEncoder::new(FrameOptions::hardened(WireFormat::Bincode));
        let envs = vec![
            Envelope::request(1, Request::Ping),
            Envelope::request(2, Request::GetThermalZones),
            Envelope::event(Event::BrightnessChanged(0.85)),
        ];

        let mut wire = BytesMut::new();
        for env in &envs {
            encoder.encode_into(env, &mut wire).unwrap();
        }

        let mut decoder = FrameDecoder::new();
        let mut decoded = Vec::new();
        for byte in &wire {
            decoder.push_bytes(&[*byte]);
            while let Some(env) = decoder.try_decode().unwrap() {
                decoded.push(env);
            }
        }
        assert_eq!(decoded, envs);
        assert_eq!(decoder.buffered_len(), 0);
        assert_eq!(decoder.stats().crc_verified_frames, 3);
    }

    #[tokio::test]
    async fn rejects_oversized_frame() {
        let huge_len = (MAX_FRAME_SIZE as u32 + 1).to_be_bytes();
        let mut cursor = std::io::Cursor::new(huge_len.to_vec());
        let err = read_frame(&mut cursor).await.unwrap_err();
        assert!(matches!(err, IpcError::FrameTooLarge { .. }));
    }

    #[tokio::test]
    async fn rejects_unsupported_version() {
        let mut env = Envelope::event(Event::ProfileChanged(PerformanceProfile::Silent));
        env.version = 99;
        let frame = encode_frame(&env, WireFormat::Json).unwrap();
        let mut cursor = std::io::Cursor::new(frame);
        let err = read_frame(&mut cursor).await.unwrap_err();
        assert!(matches!(err, IpcError::UnsupportedVersion { found: 99, .. }));
    }
}
