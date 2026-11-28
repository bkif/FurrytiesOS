//! Local Ollama HTTP/1.1 client, wire types, and chunked NDJSON streaming decoder.

pub mod client;
pub mod stream;
pub mod types;

pub use client::{OllamaClient, OllamaClientConfig};
pub use stream::{ChunkedDecoder, NdjsonStreamParser};
pub use types::{
    OllamaChatChunk, OllamaChatMessage, OllamaChatRequest, OllamaGenerateChunk,
    OllamaGenerateRequest, OllamaModelDetails, OllamaOptions, OllamaShowRequest,
    OllamaShowResponse, OllamaTagEntry, OllamaTagsResponse,
};
