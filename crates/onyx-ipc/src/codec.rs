//! Length-prefixed framing codec supporting JSON and Bincode wire formats.
//!
//! Wire layout:
//! `[u32 big-endian payload_len][u8 format_tag][payload bytes...]`
//! where `format_tag = 0x01` for JSON and `0x02` for Bincode.

use crate::protocol::{Envelope, WireFormat};
use crate::{IpcError, Result, MAX_FRAME_SIZE, PROTOCOL_VERSION};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const FORMAT_JSON: u8 = 0x01;
const FORMAT_BINCODE: u8 = 0x02;

/// Encodes an [`Envelope`] into a framed byte buffer.
pub fn encode_frame(envelope: &Envelope, format: WireFormat) -> Result<Vec<u8>> {
    let payload = match format {
        WireFormat::Json => serde_json::to_vec(envelope)?,
        WireFormat::Bincode => bincode::serialize(envelope)?,
    };

    let total_len = payload.len() + 1;
    if total_len > MAX_FRAME_SIZE {
        return Err(IpcError::FrameTooLarge {
            size: total_len,
            max: MAX_FRAME_SIZE,
        });
    }

    let mut frame = Vec::with_capacity(4 + total_len);
    frame.extend_from_slice(&(total_len as u32).to_be_bytes());
    frame.push(match format {
        WireFormat::Json => FORMAT_JSON,
        WireFormat::Bincode => FORMAT_BINCODE,
    });
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Decodes a framed payload (excluding the 4-byte length prefix) into an [`Envelope`].
pub fn decode_payload(buf: &[u8]) -> Result<Envelope> {
    if buf.is_empty() {
        return Err(IpcError::UnexpectedEof);
    }
    let format = match buf[0] {
        FORMAT_JSON => WireFormat::Json,
        FORMAT_BINCODE => WireFormat::Bincode,
        other => {
            return Err(IpcError::RemoteError(format!(
                "unknown wire format tag 0x{other:02x}"
            )))
        }
    };
    let body = &buf[1..];
    let envelope: Envelope = match format {
        WireFormat::Json => serde_json::from_slice(body)?,
        WireFormat::Bincode => bincode::deserialize(body)?,
    };
    if envelope.version != PROTOCOL_VERSION {
        return Err(IpcError::UnsupportedVersion {
            found: envelope.version,
            expected: PROTOCOL_VERSION,
        });
    }
    Ok(envelope)
}

/// Writes a framed [`Envelope`] to any async writer.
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
    use crate::types::PerformanceProfile;

    #[tokio::test]
    async fn roundtrip_json_and_bincode() {
        let env = Envelope::request(42, Request::SetProfile(PerformanceProfile::Gaming));

        for fmt in [WireFormat::Json, WireFormat::Bincode] {
            let mut buf = Vec::new();
            write_frame(&mut buf, &env, fmt).await.unwrap();
            let mut cursor = std::io::Cursor::new(buf);
            let decoded = read_frame(&mut cursor).await.unwrap();
            assert_eq!(decoded, env);
        }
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
