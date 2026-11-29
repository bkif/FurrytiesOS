//! Pure-Tokio HTTP/1.1 async client for local Ollama (`127.0.0.1:11434`).
//!
//! Supports `GET /api/tags`, `POST /api/show`, streaming `POST /api/chat`,
//! streaming `POST /api/generate`, and zero-dependency chunked NDJSON framing.

use crate::ollama::stream::{ChunkedDecoder, NdjsonStreamParser};
use crate::ollama::types::{
    OllamaChatRequest, OllamaGenerateRequest, OllamaShowRequest, OllamaShowResponse,
    OllamaTagsResponse,
};
use anyhow::{anyhow, Context, Result};
use furryties_ipc::app_types::{AiModelInfo, AiStreamChunkPayload};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use uuid::Uuid;

/// Configuration for connecting to a local or LAN Ollama server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OllamaClientConfig {
    pub host: String,
    pub port: u16,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
}

impl Default for OllamaClientConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 11434,
            connect_timeout: Duration::from_secs(3),
            read_timeout: Duration::from_secs(60),
        }
    }
}

impl OllamaClientConfig {
    /// Parses `http://host:port` or `host:port` into an [`OllamaClientConfig`].
    pub fn from_endpoint(endpoint: &str) -> Result<Self> {
        let stripped = endpoint
            .trim()
            .trim_start_matches("http://")
            .trim_end_matches('/');
        if stripped.starts_with("https://") {
            return Err(anyhow!(
                "plain TCP Ollama client expects local http:// endpoint, got '{endpoint}'"
            ));
        }
        let (host, port) = if let Some((h, p)) = stripped.rsplit_once(':') {
            let parsed_port = p
                .parse::<u16>()
                .with_context(|| format!("invalid port in endpoint '{endpoint}'"))?;
            (h.to_string(), parsed_port)
        } else {
            (stripped.to_string(), 11434)
        };
        if host.is_empty() {
            return Err(anyhow!("empty host in Ollama endpoint '{endpoint}'"));
        }
        Ok(Self {
            host,
            port,
            ..Default::default()
        })
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

/// Async pure-Tokio Ollama client.
#[derive(Debug, Clone)]
pub struct OllamaClient {
    pub config: OllamaClientConfig,
}

impl OllamaClient {
    pub fn new(config: OllamaClientConfig) -> Self {
        Self { config }
    }

    pub fn from_endpoint(endpoint: &str) -> Result<Self> {
        Ok(Self::new(OllamaClientConfig::from_endpoint(endpoint)?))
    }

    async fn connect(&self) -> Result<TcpStream> {
        let addr = (self.config.host.as_str(), self.config.port);
        timeout(self.config.connect_timeout, TcpStream::connect(addr))
            .await
            .map_err(|_| {
                anyhow!(
                    "timed out connecting to Ollama at {}:{}",
                    self.config.host,
                    self.config.port
                )
            })?
            .with_context(|| {
                format!(
                    "Ollama unreachable at {}:{}",
                    self.config.host, self.config.port
                )
            })
    }

    /// Probes whether Ollama is listening and responds to `GET /api/tags`.
    pub async fn health_check(&self) -> bool {
        self.list_models().await.is_ok()
    }

    /// Fetches all locally installed models via `GET /api/tags`.
    pub async fn list_models(&self) -> Result<Vec<AiModelInfo>> {
        let (status, body) = self.request_buffered("GET", "/api/tags", None).await?;
        if status != 200 {
            return Err(anyhow!("Ollama /api/tags returned HTTP {status}: {body}"));
        }
        let parsed: OllamaTagsResponse =
            serde_json::from_str(&body).context("failed parsing Ollama /api/tags JSON")?;
        Ok(parsed
            .models
            .iter()
            .map(|m| m.to_ipc_model_info())
            .collect())
    }

    /// Fetches detailed model parameters/template via `POST /api/show`.
    pub async fn show_model(&self, model: &str) -> Result<OllamaShowResponse> {
        let payload = serde_json::to_string(&OllamaShowRequest {
            name: model.to_string(),
        })?;
        let (status, body) = self
            .request_buffered("POST", "/api/show", Some(&payload))
            .await?;
        if status != 200 {
            return Err(anyhow!("Ollama /api/show returned HTTP {status}: {body}"));
        }
        serde_json::from_str(&body).context("failed parsing Ollama /api/show JSON")
    }

    /// Streams a chat completion from `POST /api/chat`, invoking `on_chunk` for each decoded delta.
    pub async fn chat_stream<F>(
        &self,
        session_id: Uuid,
        req: &OllamaChatRequest,
        mut on_chunk: F,
    ) -> Result<String>
    where
        F: FnMut(AiStreamChunkPayload),
    {
        let body = serde_json::to_string(req)?;
        let mut stream = self.connect().await?;
        self.write_http_request(&mut stream, "POST", "/api/chat", Some(&body))
            .await?;

        let (status, is_chunked, initial_body) = self.read_response_headers(&mut stream).await?;
        if status != 200 {
            let mut rest = initial_body;
            let _ = stream.read_to_end(&mut rest).await;
            return Err(anyhow!(
                "Ollama /api/chat returned HTTP {status}: {}",
                String::from_utf8_lossy(&rest)
            ));
        }

        let mut chunked_dec = ChunkedDecoder::new();
        let mut parser = NdjsonStreamParser::new(session_id, &req.model);
        let mut accumulated = String::new();

        let feed_bytes = |raw: &[u8],
                          is_chunked: bool,
                          dec: &mut ChunkedDecoder,
                          parser: &mut NdjsonStreamParser,
                          acc: &mut String,
                          cb: &mut F|
         -> Result<bool> {
            let decoded = if is_chunked {
                dec.push(raw)?
            } else {
                raw.to_vec()
            };
            let mut finished = false;
            for chunk in parser.push_chat_bytes(&decoded)? {
                acc.push_str(&chunk.delta);
                if chunk.done {
                    finished = true;
                }
                cb(chunk);
            }
            Ok(finished || (is_chunked && dec.is_finished()))
        };

        if !initial_body.is_empty()
            && feed_bytes(
                &initial_body,
                is_chunked,
                &mut chunked_dec,
                &mut parser,
                &mut accumulated,
                &mut on_chunk,
            )?
        {
            return Ok(accumulated);
        }

        let mut read_buf = [0u8; 4096];
        loop {
            let n = timeout(self.config.read_timeout, stream.read(&mut read_buf))
                .await
                .map_err(|_| anyhow!("Ollama chat stream read timed out"))??;
            if n == 0 {
                for chunk in parser.finish_chat()? {
                    accumulated.push_str(&chunk.delta);
                    on_chunk(chunk);
                }
                break;
            }
            if feed_bytes(
                &read_buf[..n],
                is_chunked,
                &mut chunked_dec,
                &mut parser,
                &mut accumulated,
                &mut on_chunk,
            )? {
                break;
            }
        }

        Ok(accumulated)
    }

    /// Streams a raw prompt completion from `POST /api/generate`.
    pub async fn generate_stream<F>(
        &self,
        session_id: Uuid,
        req: &OllamaGenerateRequest,
        mut on_chunk: F,
    ) -> Result<String>
    where
        F: FnMut(AiStreamChunkPayload),
    {
        let body = serde_json::to_string(req)?;
        let mut stream = self.connect().await?;
        self.write_http_request(&mut stream, "POST", "/api/generate", Some(&body))
            .await?;

        let (status, is_chunked, initial_body) = self.read_response_headers(&mut stream).await?;
        if status != 200 {
            let mut rest = initial_body;
            let _ = stream.read_to_end(&mut rest).await;
            return Err(anyhow!(
                "Ollama /api/generate returned HTTP {status}: {}",
                String::from_utf8_lossy(&rest)
            ));
        }

        let mut chunked_dec = ChunkedDecoder::new();
        let mut parser = NdjsonStreamParser::new(session_id, &req.model);
        let mut accumulated = String::new();

        let mut handle = |raw: &[u8]| -> Result<bool> {
            let decoded = if is_chunked {
                chunked_dec.push(raw)?
            } else {
                raw.to_vec()
            };
            let mut done = false;
            for chunk in parser.push_generate_bytes(&decoded)? {
                accumulated.push_str(&chunk.delta);
                if chunk.done {
                    done = true;
                }
                on_chunk(chunk);
            }
            Ok(done || (is_chunked && chunked_dec.is_finished()))
        };

        if !initial_body.is_empty() && handle(&initial_body)? {
            return Ok(accumulated);
        }

        let mut read_buf = [0u8; 4096];
        loop {
            let n = timeout(self.config.read_timeout, stream.read(&mut read_buf))
                .await
                .map_err(|_| anyhow!("Ollama generate stream read timed out"))??;
            if n == 0 {
                break;
            }
            if handle(&read_buf[..n])? {
                break;
            }
        }

        Ok(accumulated)
    }

    async fn request_buffered(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<(u16, String)> {
        let mut stream = self.connect().await?;
        self.write_http_request(&mut stream, method, path, body)
            .await?;
        let (status, is_chunked, mut raw_body) = self.read_response_headers(&mut stream).await?;
        let mut tail = Vec::new();
        timeout(self.config.read_timeout, stream.read_to_end(&mut tail))
            .await
            .map_err(|_| anyhow!("Ollama HTTP read timed out"))??;
        raw_body.extend_from_slice(&tail);

        let decoded = if is_chunked {
            let mut dec = ChunkedDecoder::new();
            dec.push(&raw_body)?
        } else {
            raw_body
        };
        Ok((status, String::from_utf8_lossy(&decoded).to_string()))
    }

    async fn write_http_request(
        &self,
        stream: &mut TcpStream,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<()> {
        let payload = body.unwrap_or("");
        let req = if body.is_some() {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: furryties-ai/0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                self.config.host,
                self.config.port,
                payload.len()
            )
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: furryties-ai/0.1\r\nConnection: close\r\n\r\n",
                self.config.host, self.config.port
            )
        };
        stream.write_all(req.as_bytes()).await?;
        stream.flush().await?;
        Ok(())
    }

    async fn read_response_headers(&self, stream: &mut TcpStream) -> Result<(u16, bool, Vec<u8>)> {
        let mut buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 1024];
        let header_end = loop {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
            let n = timeout(self.config.read_timeout, stream.read(&mut tmp))
                .await
                .map_err(|_| anyhow!("timed out waiting for HTTP headers"))??;
            if n == 0 {
                return Err(anyhow!("connection closed before HTTP headers completed"));
            }
            buf.extend_from_slice(&tmp[..n]);
            if buf.len() > 65_536 {
                return Err(anyhow!("HTTP headers exceeded 64 KiB limit"));
            }
        };

        let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let remainder = buf[header_end + 4..].to_vec();

        let status_line = header_text
            .lines()
            .next()
            .ok_or_else(|| anyhow!("empty HTTP status line"))?;
        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| anyhow!("invalid HTTP status line '{status_line}'"))?;

        let is_chunked = header_text.lines().any(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("transfer-encoding:") && lower.contains("chunked")
        });

        Ok((status_code, is_chunked, remainder))
    }
}
