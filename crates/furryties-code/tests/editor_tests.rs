//! Integration tests for `furryties-code`: chunked UTF-8 rope buffer, branching undo/redo,
//! multi-cursor edits & bracket matching, incremental multi-language syntax lexer,
//! LSP 3.17 framing/diagnostics/completions, workspace search/replace, and Liquid Glass UI.

use furryties_code::buffer::cursor::{compute_auto_indent, find_matching_bracket};
use furryties_code::buffer::{CursorSet, Motion, TextBuffer, UndoTree};
use furryties_code::lsp::{
    encode_lsp_frame, expand_snippet, rank_completions, CompletionKind, JsonRpcMessage,
    LspClientSession, LspCompletionItem, LspFrameDecoder, LspLifecycle, LspPosition, LspSeverity,
};
use furryties_code::search::{replace_all_in_buffer, search_buffer, search_workspace_files, SearchOptions};
use furryties_code::syntax::{lex_line, LanguageId, LineLexState, SyntaxCache, TokenKind};
use furryties_code::workspace::DockTab;
use furryties_code::CodeApp;
use furryties_ipc::app_types::ServiceState;
use serde_json::json;
use std::fs;
use uuid::Uuid;

#[test]
fn chunked_rope_utf8_branching_undo_and_multicursor() {
    let mut buf = TextBuffer::from_str_content("fn main() {\n    let café = 1;\n    let café = 2;\n}\n");
    assert_eq!(buf.len_lines(), 5);
    assert_eq!(buf.line(1).unwrap(), "    let café = 1;");

    let byte = buf.line_col_to_byte(1, 8);
    assert_eq!(buf.byte_to_line_col(byte), (1, 8));

    // Bracket matching
    let open_brace = buf.to_string_content().find('{').unwrap();
    let close_brace = find_matching_bracket(&buf, open_brace).unwrap();
    assert_eq!(buf.slice(close_brace, close_brace + 1), "}");
    assert_eq!(find_matching_bracket(&buf, close_brace), Some(open_brace));
    assert_eq!(compute_auto_indent("    if ok {", 4), "        ");

    // Multi-cursor simultaneous edit + branching undo/redo
    let mut cursors = CursorSet::single(buf.line_col_to_byte(1, 8));
    cursors.add_cursor(buf.line_col_to_byte(2, 8), &buf);
    assert_eq!(cursors.selections().len(), 2);

    let mut tree = UndoTree::new();
    let grp1 = cursors.insert_text(&mut buf, "mut ");
    tree.record(grp1);
    assert!(buf.line(1).unwrap().contains("let mut café = 1;"));
    assert!(buf.line(2).unwrap().contains("let mut café = 2;"));

    // Undo and create an alternate branch
    let restored = tree.undo(&mut buf).unwrap();
    cursors.restore_positions(&restored, &buf);
    assert!(!buf.line(1).unwrap().contains("mut "));

    let grp2 = cursors.insert_text(&mut buf, "const_");
    tree.record(grp2);
    assert!(buf.line(1).unwrap().contains("let const_café = 1;"));

    // Switch back to branch 0 from root
    tree.undo(&mut buf);
    assert_eq!(tree.branch_count_at_current(), 2);
    assert!(tree.select_branch(0));
    tree.redo(&mut buf);
    assert!(buf.line(1).unwrap().contains("let mut café = 1;"));

    // Word motions
    cursors.collapse_to_primary();
    cursors.move_all(Motion::LineStart, false, &buf);
    cursors.move_all(Motion::WordRight, false, &buf);
    assert!(cursors.primary().head > 0);
}

#[test]
fn incremental_multilanguage_lexer_and_syntax_cache() {
    let rust_code = "#[derive(Debug)]\n/* outer /* nested */\nstill comment */\npub fn demo(x: u32) -> String {\n    println!(\"hi {}\", x);\n}\n";
    let buf = TextBuffer::from_str_content(rust_code);
    let mut cache = SyntaxCache::new(LanguageId::Rust);
    cache.sync(&buf, 0);

    assert_eq!(cache.tokens_for_line(0)[0].kind, TokenKind::Attribute);
    assert_eq!(cache.tokens_for_line(2)[0].kind, TokenKind::Comment);
    let line3 = cache.tokens_for_line(3);
    assert!(line3.iter().any(|t| t.kind == TokenKind::Keyword));
    assert!(line3.iter().any(|t| t.kind == TokenKind::Function));
    assert!(line3.iter().any(|t| t.kind == TokenKind::TypeName));
    let line4 = cache.tokens_for_line(4);
    assert!(line4.iter().any(|t| t.kind == TokenKind::Macro));
    assert!(line4.iter().any(|t| t.kind == TokenKind::StringLit));

    let (md_toks, _) = lex_line(LanguageId::Markdown, "## FurrytiesOS Architecture", LineLexState::default());
    assert_eq!(md_toks[0].kind, TokenKind::Heading);

    let (json_toks, _) = lex_line(LanguageId::Json, r#"{"blur_radius": 18.0}"#, LineLexState::default());
    assert!(json_toks.iter().any(|t| t.kind == TokenKind::Property));
    assert!(json_toks.iter().any(|t| t.kind == TokenKind::NumberLit));
}

#[test]
fn lsp_framing_initialize_diagnostics_and_completion_snippets() {
    let dir = std::env::temp_dir().join(format!("furryties-code-lsp-{}", Uuid::new_v4()));
    let file_path = dir.join("src/main.rs");

    let mut session = LspClientSession::new("rust-analyzer", dir.clone());
    let (init_id, init_req) = session.build_initialize_request();
    assert_eq!(session.lifecycle, LspLifecycle::Initializing);

    // Roundtrip Content-Length streaming decode across partial chunks
    let framed = encode_lsp_frame(&init_req).unwrap();
    let mut dec = LspFrameDecoder::new();
    dec.push(&framed[..12]);
    assert!(dec.next_message().unwrap().is_none());
    dec.push(&framed[12..]);
    let decoded = dec.next_message().unwrap().unwrap();
    assert_eq!(decoded.id, Some(init_id));

    // Server replies to initialize -> client becomes Ready and emits `initialized`
    let init_resp = JsonRpcMessage::response(init_id, json!({ "capabilities": {} }));
    let followup = session.handle_incoming(&init_resp).expect("initialized notification");
    assert_eq!(session.lifecycle, LspLifecycle::Ready);
    assert!(String::from_utf8_lossy(&followup).contains("initialized"));

    // Incoming publishDiagnostics notification
    let diag_notif = JsonRpcMessage::notification(
        "textDocument/publishDiagnostics",
        json!({
            "uri": format!("file://{}", file_path.display()),
            "diagnostics": [
                {
                    "range": { "start": { "line": 4, "character": 8 }, "end": { "line": 4, "character": 15 } },
                    "severity": 1,
                    "source": "rustc",
                    "message": "mismatched types"
                },
                {
                    "range": { "start": { "line": 9, "character": 2 }, "end": { "line": 9, "character": 5 } },
                    "severity": 2,
                    "source": "clippy",
                    "message": "unused variable"
                }
            ]
        }),
    );
    session.handle_incoming(&diag_notif);
    assert_eq!(session.diagnostics.totals(), (1, 1));
    assert_eq!(session.diagnostics.line_severity(&file_path, 4), Some(LspSeverity::Error));
    let next = session
        .diagnostics
        .next_diagnostic(&file_path, LspPosition { line: 4, character: 8 })
        .unwrap();
    assert_eq!(next.range.start.line, 9);

    let ipc_summary = session.diagnostics.to_ipc_summary(&dir, &file_path);
    assert_eq!(ipc_summary.errors, 1);
    assert_eq!(ipc_summary.warnings, 1);

    // Completions & snippet expansion
    let items = vec![
        LspCompletionItem {
            label: "render_frame".into(),
            kind: CompletionKind::Method,
            detail: Some("fn(&self)".into()),
            insert_text: Some("render_frame(${1:width}, ${2:height})".into()),
            is_snippet: true,
            sort_text: None,
        },
        LspCompletionItem {
            label: "read_dir".into(),
            kind: CompletionKind::Function,
            detail: None,
            insert_text: None,
            is_snippet: false,
            sort_text: None,
        },
    ];
    let ranked = rank_completions(&items, "rf", 5);
    assert_eq!(ranked[0].item.label, "render_frame");
    let (expanded, caret) = expand_snippet("render_frame(${1:1280}, ${2:720})");
    assert_eq!(expanded, "render_frame(1280, 720)");
    assert_eq!(caret, "render_frame(".len());
}

#[test]
fn workspace_quick_open_search_replace_and_ui_render() {
    let dir = std::env::temp_dir().join(format!("furryties-code-ws-{}", Uuid::new_v4()));
    fs::create_dir_all(dir.join("src")).unwrap();
    let main_rs = dir.join("src/main.rs");
    let lib_rs = dir.join("src/lib.rs");
    fs::write(&main_rs, "fn main() {\n    let alpha = 1;\n    println!(\"{alpha}\");\n}\n").unwrap();
    fs::write(&lib_rs, "pub fn alpha_helper() -> u32 { 42 }\n").unwrap();

    let mut app = CodeApp::open(&dir);
    let quick = app.workspace.file_tree.quick_open("mrs", 5);
    assert!(quick.contains(&main_rs));

    let ws_matches = search_workspace_files(
        &app.workspace.file_tree.all_files,
        "alpha",
        &SearchOptions::default(),
        20,
    )
    .unwrap();
    assert_eq!(ws_matches.len(), 3);

    app.workspace.open_file(&main_rs, Some(2), Some(5)).unwrap();
    {
        let tab = app.workspace.current_tab_mut().unwrap();
        let buf_matches = search_buffer(&tab.buffer, "alpha", &SearchOptions::default()).unwrap();
        assert_eq!(buf_matches.len(), 2);
        let group = replace_all_in_buffer(&mut tab.buffer, "alpha", "beta", &SearchOptions::default())
            .unwrap()
            .unwrap();
        tab.history.record(group);
        assert!(tab.buffer.to_string_content().contains("let beta = 1;"));
        tab.save().unwrap();
        assert!(!tab.buffer.dirty);
    }

    // Render all IDE states & bottom dock tabs
    app.workspace.dock.push_output("cargo build finished");
    app.workspace.dock.record_command("cargo test");
    for state in [
        ServiceState::Loading,
        ServiceState::Empty,
        ServiceState::Error("LSP crashed".into()),
        ServiceState::Ready(()),
    ] {
        app.workspace.state = state;
        for dock_tab in [DockTab::Problems, DockTab::Output, DockTab::Terminal] {
            app.workspace.dock.active_tab = dock_tab;
            let batch = app.render_frame(1440.0, 900.0, 30);
            assert!(!batch.commands.is_empty());
        }
    }

    let _ = fs::remove_dir_all(&dir);
}
