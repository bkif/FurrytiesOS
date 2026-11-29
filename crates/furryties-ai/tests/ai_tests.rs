//! Comprehensive integration tests for `furryties-ai`:
//! - Incremental HTTP/1.1 chunked transfer-encoding decoder across byte-level splits
//! - Live loopback TCP mock Ollama server (`GET /api/tags`, chunked NDJSON `POST /api/chat`, `POST /api/generate`)
//! - Token-budgeted sliding conversation memory with rolling summary compaction
//! - Local workspace BM25 RAG indexer & exact line-range citations
//! - Dynamic FurrytiesOS system prompt builder with live `SystemStatus` telemetry
//! - Structured `furryties-tool` parser, allowlist sandbox (blocks shell/sudo/path traversal),
//!   confirmation approval/denial queue, IPC `Request` mapping, and security audit trail
//! - Liquid Glass `furryties-ui` drawer rendering across all `ServiceState` variants & approval cards

use furryties_ai::actions::{
    classify_and_validate, extract_tool_calls, strip_tool_blocks, AuditOutcome, ToolExecutor,
    ToolRiskLevel,
};
use furryties_ai::context::{
    build_system_prompt, ConversationMemory, SystemPromptConfig, WorkspaceRagIndex,
};
use furryties_ai::ollama::{
    ChunkedDecoder, OllamaClient, OllamaClientConfig, OllamaGenerateRequest,
};
use furryties_ai::AiApp;
use furryties_ipc::app_types::{AiRole, ServiceState};
use furryties_ipc::protocol::{CompositorAction, Request};
use furryties_ipc::types::{PerformanceProfile, SystemStatus, WorkspaceSnapshot};
use furryties_ui::math::Vec2;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

fn encode_http_chunk(data: &str) -> String {
    format!("{:x}\r\n{}\r\n", data.len(), data)
}

#[test]
fn test_chunked_decoder_handles_arbitrary_byte_splits() {
    let part1 = r#"{"model":"qwen","message":{"role":"assistant","content":"Hello "},"done":false}"#;
    let part2 = r#"{"model":"qwen","message":{"role":"assistant","content":"Furryties!"},"done":true}"#;
    let wire = format!(
        "{}{}{}",
        encode_http_chunk(&format!("{part1}\n")),
        encode_http_chunk(&format!("{part2}\n")),
        "0\r\n\r\n"
    );

    let mut dec = ChunkedDecoder::new();
    let mut decoded = Vec::new();
    // Feed 3 bytes at a time to stress-test incremental state transitions
    for chunk in wire.as_bytes().chunks(3) {
        decoded.extend_from_slice(&dec.push(chunk).expect("valid chunked stream"));
    }
    assert!(dec.is_finished());
    let text = String::from_utf8(decoded).unwrap();
    assert!(text.contains("Hello "));
    assert!(text.contains("Furryties!"));
}

#[tokio::test]
async fn test_live_mock_ollama_tags_and_chunked_ndjson_streaming() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = tokio::spawn(async move {
        // Handle 3 sequential requests: /api/tags, /api/chat (chunked NDJSON), /api/generate
        for _ in 0..3 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = vec![0u8; 4096];
            let n = sock.read(&mut req_buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&req_buf[..n]);

            if req_text.starts_with("GET /api/tags") {
                let body = r#"{"models":[{"name":"qwen2.5-coder:7b","size":4700000000,"details":{"family":"qwen2","parameter_size":"7.6B","quantization_level":"Q4_K_M"}}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            } else if req_text.starts_with("POST /api/chat") {
                let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                sock.write_all(headers.as_bytes()).await.unwrap();

                let c1 = r#"{"model":"qwen2.5-coder:7b","message":{"role":"assistant","content":"Switching to Gaming profile.\n```furryties-tool\n"},"done":false}"#;
                let c2 = r#"{"model":"qwen2.5-coder:7b","message":{"role":"assistant","content":"{\"tool\":\"set_profile\",\"args\":{\"profile\":\"gaming\"}}\n```"},"done":false}"#;
                let c3 = r#"{"model":"qwen2.5-coder:7b","message":{"role":"assistant","content":""},"done":true,"eval_count":48,"eval_duration":1000000000}"#;

                for line in [c1, c2, c3] {
                    let frame = encode_http_chunk(&format!("{line}\n"));
                    sock.write_all(frame.as_bytes()).await.unwrap();
                    sock.flush().await.unwrap();
                }
                sock.write_all(b"0\r\n\r\n").await.unwrap();
            } else if req_text.starts_with("POST /api/generate") {
                let body = concat!(
                    "{\"model\":\"qwen2.5-coder:7b\",\"response\":\"Rust \",\"done\":false}\n",
                    "{\"model\":\"qwen2.5-coder:7b\",\"response\":\"Wayland\",\"done\":true,\"eval_count\":20,\"eval_duration\":500000000}\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        }
    });

    let cfg = OllamaClientConfig {
        host: "127.0.0.1".into(),
        port,
        connect_timeout: Duration::from_secs(2),
        read_timeout: Duration::from_secs(5),
    };
    let mut app = AiApp::new(cfg.clone(), "qwen2.5-coder:7b", 4096);

    // 1. Model discovery via GET /api/tags
    assert!(app.refresh_models().await);
    assert_eq!(app.ui.available_models.len(), 1);
    assert_eq!(app.ui.available_models[0].parameter_size, "7.6B");

    // 2. Streaming chat via chunked NDJSON + automatic tool extraction & confirmation queueing
    let mut streamed_deltas = Vec::new();
    let result = app
        .ask_streaming("Enable gaming mode please", 0, |chunk| {
            streamed_deltas.push(chunk.delta.clone());
        })
        .await
        .expect("streaming chat should succeed");

    assert_eq!(result.chunks_received, 3);
    assert!(result.reply_text.contains("Switching to Gaming profile."));
    assert!((result.tokens_per_sec.unwrap() - 48.0).abs() < 0.1);
    assert_eq!(result.pending_confirmations, 1);

    // Approve the queued tool call and verify the emitted IPC Request
    let pending_id = app.executor.pending[0].id;
    let ipc_req = app.executor.approve(pending_id).expect("approved request");
    assert_eq!(ipc_req, Request::SetProfile(PerformanceProfile::Gaming));

    // 3. Direct /api/generate streaming check
    let client = OllamaClient::new(cfg);
    let gen_text = client
        .generate_stream(
            Uuid::new_v4(),
            &OllamaGenerateRequest {
                model: "qwen2.5-coder:7b".into(),
                prompt: "Say Rust Wayland".into(),
                system: None,
                stream: true,
                options: None,
            },
            |_| {},
        )
        .await
        .expect("generate stream should succeed");
    assert_eq!(gen_text, "Rust Wayland");

    server.await.unwrap();
}

#[test]
fn test_sliding_conversation_memory_and_compaction() {
    let mut mem = ConversationMemory::new(260, "You are Furryties AI.");
    for i in 0..10 {
        mem.push(
            AiRole::User,
            format!("User question number {i} asking about Arch Linux Btrfs snapshots and Liquid Glass shaders in detail."),
        );
        mem.push(
            AiRole::Assistant,
            format!("Assistant detailed technical answer {i} explaining Kawase blur and subvolume rollback."),
        );
    }

    assert!(mem.evicted_turns_count > 0);
    assert!(!mem.rolling_summary.is_empty());
    assert!(mem.turns.len() >= 2);
    let msgs = mem.build_prompt_messages();
    assert_eq!(msgs[0].role, AiRole::System);
    assert!(msgs[1].content.contains("Earlier conversation summary"));
}

#[test]
fn test_bm25_rag_indexer_and_system_prompt_injection() {
    let mut rag = WorkspaceRagIndex::new();
    rag.index_document(
        "crates/furryties-compositor/src/blur.rs",
        "pub fn dual_kawase_downsample(radius: f32) -> f32 {\n    // Snell refraction & Liquid Glass blur pass\n    radius * 1.48\n}\n",
        10,
    );
    rag.index_document(
        "crates/furryties-pkg/src/alpm/version.rs",
        "pub fn vercmp(a: &str, b: &str) -> Ordering {\n    // Arch Linux libalpm epoch version comparator\n    Ordering::Equal\n}\n",
        10,
    );

    let hits = rag.query("Liquid Glass kawase refraction", 2);
    assert!(!hits.is_empty());
    assert!(hits[0].path.to_string_lossy().contains("blur.rs"));
    assert_eq!(hits[0].start_line, 1);

    let mut status = SystemStatus::default();
    status.profile = PerformanceProfile::DevAi;
    status.metrics.gpu.name = "NVIDIA RTX 4090".into();
    status.metrics.gpu.vram_total_mib = 24576;
    status.workspaces.push(WorkspaceSnapshot {
        id: 1,
        name: "Code".into(),
        active: true,
        layout: "dwindle".into(),
        windows: Vec::new(),
    });

    let prompt = build_system_prompt(Some(&status), &hits, &SystemPromptConfig::default());
    assert!(prompt.contains("NVIDIA RTX 4090"));
    assert!(prompt.contains("WS 1 'Code' (ACTIVE)"));
    assert!(prompt.contains("Citation [1]"));
    assert!(prompt.contains("```furryties-tool"));
}

#[test]
fn test_tool_parser_sandbox_security_and_audit_log() {
    let reply = r#"
Checking system state and workspace, and attempting unsafe shell:
```furryties-tool
{"tool": "get_status", "args": {}}
```
```furryties-tool
{"tool": "switch_workspace", "args": {"id": 3}}
```
```furryties-tool
{"tool": "shell", "args": {"cmd": "rm -rf /"}}
```
```furryties-tool
{"tool": "open_file", "args": {"path": "../../etc/shadow"}}
```
"#;

    let parsed = extract_tool_calls(reply);
    assert_eq!(parsed.len(), 4);
    assert!(!strip_tool_blocks(reply).contains("furryties-tool"));

    // Verify individual classifications
    assert_eq!(classify_and_validate(&parsed[0]).risk, ToolRiskLevel::SafeReadOnly);
    assert_eq!(classify_and_validate(&parsed[1]).risk, ToolRiskLevel::ConfirmRequired);
    assert_eq!(classify_and_validate(&parsed[2]).risk, ToolRiskLevel::Denied);
    assert_eq!(classify_and_validate(&parsed[3]).risk, ToolRiskLevel::Denied);

    let mut exec = ToolExecutor::default();
    let immediate = exec.ingest_assistant_response(reply);
    assert_eq!(immediate, vec![Request::GetStatus]);
    assert_eq!(exec.pending.len(), 1);
    assert_eq!(
        exec.pending[0].ipc_request,
        Request::CompositorCommand(CompositorAction::SwitchWorkspace { id: 3 })
    );

    // Deny the pending action and verify audit trail
    let pending_id = exec.pending[0].id;
    assert!(exec.deny(pending_id));
    assert!(exec.pending.is_empty());
    assert!(exec
        .audit_log
        .iter()
        .any(|e| e.outcome == AuditOutcome::BlockedBySandbox && e.tool == "shell"));
    assert!(exec
        .audit_log
        .iter()
        .any(|e| e.outcome == AuditOutcome::DeniedByUser && e.tool == "switch_workspace"));
}

#[test]
fn test_ai_app_ui_renders_all_states_citations_and_approvals() {
    let mut app = AiApp::new(OllamaClientConfig::default(), "qwen2.5-coder:7b", 8192);
    app.rag.index_document("README.md", "FurrytiesOS Liquid Glass architecture guide\n", 10);
    app.ui.active_citations = app.rag.query("Liquid Glass", 2);
    app.memory.push(AiRole::User, "Switch volume to 50%");
    app.executor.ingest_assistant_response(
        "```furryties-tool\n{\"tool\": \"set_volume\", \"args\": {\"level\": 0.5}}\n```",
    );
    app.ui.streaming_reply = Some("Adjusting PipeWire sink...".into());
    app.ui.last_tokens_per_sec = Some(62.4);

    for state in [
        ServiceState::Loading,
        ServiceState::Empty,
        ServiceState::Error("connection refused".into()),
        ServiceState::HardwareFallback {
            data: (),
            reason: "Ollama daemon stopped".into(),
        },
        ServiceState::Ready(()),
    ] {
        app.ui.service_state = state;
        let batch = app.render_frame(Vec2::new(560.0, 860.0));
        assert!(!batch.commands.is_empty());
    }
}
