//! Comprehensive integration tests for `furryties-term`:
//! - VT100/VT220/xterm CSI movement, erase, insert/delete, scroll regions, DSR/DA
//! - SGR 16/256/TrueColor, curly/double underline, bold/italic/inverse/strikethrough
//! - OSC 0/2 title, OSC 7 CWD percent-decode, OSC 8 hyperlinks, OSC 52 base64 clipboard, OSC 133 prompt marks
//! - Alternate screen buffer (`?1049`) save/restore
//! - Soft-wrap line reflow across resize
//! - Character/Word/Line/Block selection, URL detection, and incremental regex search
//! - Multi-tab split trees, directional focus, zoom, and WGSL GPU frame batch compilation

use furryties_ipc::types::ThemeTokens;
use furryties_term::ansi::osc::{OscProgressState, PromptMarkKind};
use furryties_term::ansi::sgr::{CellFlags, UnderlineStyle};
use furryties_term::ansi::AnsiProcessor;
use furryties_term::config::{CursorStyle, TerminalConfig};
use furryties_term::gpu_render::TermGpuRenderer;
use furryties_term::grid::selection::{detect_url_at, expand_word_bounds, GridPoint, Selection, SelectionMode};
use furryties_term::splits::{PaneDirection, SplitAxis};
use furryties_term::tabs::TabManager;
use furryties_ui::math::Rect;

#[test]
fn sgr_truecolor_256_underlines_and_theme_sync() {
    let mut proc = AnsiProcessor::new(40, 10);
    // TrueColor fg + 256-color bg (index 196 = bright red) + bold + curly underline (4:3) + strikethrough (9)
    proc.advance(b"\x1b[1;4:3;9;38;2;255;128;64;48;5;196mFurryties\x1b[0m!");

    let c0 = proc.grid.lines[0].cells[0];
    assert_eq!(c0.ch, 'O');
    assert_eq!(c0.fg, [255, 128, 64]);
    assert_eq!(c0.bg, [255, 0, 0]); // xterm cube 196 => 255,0,0
    assert!(c0.bold());
    assert!(c0.flags.contains(CellFlags::STRIKETHROUGH));
    assert_eq!(c0.underline, UnderlineStyle::Curly);

    let bang = proc.grid.lines[0].cells[4];
    assert_eq!(bang.ch, '!');
    assert!(!bang.bold());
    assert_eq!(bang.underline, UnderlineStyle::None);
}

#[test]
fn csi_scroll_region_insert_delete_alt_screen_and_dsr() {
    let mut proc = AnsiProcessor::new(20, 6);
    proc.advance(b"Line0\r\nLine1\r\nLine2\r\nLine3\r\nLine4\r\nLine5");

    // Set scroll region to rows 2..=4 (1-based: 2..4 -> 0-based: 1..=3)
    proc.advance(b"\x1b[2;4r\x1b[4;1H\r\nInserted");
    assert_eq!(proc.grid.lines[0].to_plain_string(), "Line0");
    assert_eq!(proc.grid.lines[1].to_plain_string(), "Line2");
    assert_eq!(proc.grid.lines[3].to_plain_string(), "Inserted");
    assert_eq!(proc.grid.lines[5].to_plain_string(), "Line5");

    // Enter alt screen (?1049h), draw, and leave (?1049l) -> restores primary screen
    proc.advance(b"\x1b[?1049hALT-SCREEN\x1b[?1049l");
    assert!(!proc.grid.modes.alt_screen);
    assert_eq!(proc.grid.lines[0].to_plain_string(), "Line0");

    // Cursor position report (DSR 6n) and DECSCUSR beam cursor
    proc.advance(b"\x1b[3;5H\x1b[6n\x1b[5 q");
    assert_eq!(proc.grid.cursor_style, CursorStyle::Beam);
    let responses = proc.grid.drain_pty_responses();
    assert_eq!(responses, vec![b"\x1b[3;5R".to_vec()]);
}

#[test]
fn osc_title_cwd_hyperlinks_clipboard_progress_and_prompt_marks() {
    let mut proc = AnsiProcessor::new(60, 10);
    proc.advance(b"\x1b]2;Furryties Dev Shell\x07");
    proc.advance(b"\x1b]7;file://furryties-host/home/dev/my%20project\x07");
    proc.advance(b"\x1b]9;4;1;75\x07");
    proc.advance(b"\x1b]52;c;T255eCBPUw==\x07"); // "FurrytiesOS"
    proc.advance(b"\x1b]133;A\x07$ \x1b]8;id=doc1;https://furryties-os.org/docs\x07Docs\x1b]8;;\x07\r\n");

    assert_eq!(proc.grid.title, "Furryties Dev Shell");
    assert_eq!(proc.grid.working_dir.as_deref(), Some("/home/dev/my project"));
    assert_eq!(proc.grid.progress, OscProgressState::Normal(75));
    assert_eq!(proc.grid.clipboard_outbox.pop_front().as_deref(), Some("FurrytiesOS"));
    assert_eq!(proc.grid.lines[0].prompt_mark, Some(PromptMarkKind::PromptStart));

    let link_id = proc.grid.lines[0].cells[2].hyperlink_id;
    assert_ne!(link_id, 0);
    let link = proc.grid.hyperlinks.get(link_id).unwrap();
    assert_eq!(link.uri, "https://furryties-os.org/docs");
    assert_eq!(link.user_id.as_deref(), Some("doc1"));
}

#[test]
fn soft_wrap_resize_reflow_selection_url_and_regex_search() {
    let mut proc = AnsiProcessor::new(10, 4);
    proc.advance(b"abcdefghijklmno\r\nvisit https://furryties.dev/docs now");
    // 6 physical rows on a 4-row viewport pushes the first 2 wrapped rows into scrollback.
    assert_eq!(proc.grid.scrollback.len(), 2);
    assert!(proc.grid.scrollback.get(0).unwrap().wrapped);
    assert_eq!(proc.grid.scrollback.get(0).unwrap().to_plain_string(), "abcdefghij");
    assert_eq!(proc.grid.scrollback.get(1).unwrap().to_plain_string(), "klmno");

    // Widen to 40 cols -> soft-wrapped rows rejoin and pull back from scrollback into visible screen.
    proc.grid.resize(40, 4);
    assert_eq!(proc.grid.scrollback.len(), 0);
    assert_eq!(proc.grid.lines[0].to_plain_string(), "abcdefghijklmno");
    assert!(!proc.grid.lines[0].wrapped);
    assert_eq!(proc.grid.lines[1].to_plain_string(), "visit https://furryties.dev/docs now");

    // URL detection & word boundary expansion
    let url = detect_url_at(&proc.grid.lines[1], 10).unwrap();
    assert_eq!(url, "https://furryties.dev/docs");
    let (ws, we) = expand_word_bounds(&proc.grid.lines[1], 1);
    assert_eq!((ws, we), (0, 4)); // "visit"

    // Selection text extraction across lines
    let mut sel = Selection::start(GridPoint { line: 0, col: 0 }, SelectionMode::Character);
    sel.update(GridPoint { line: 1, col: 4 });
    proc.grid.selection = Some(sel);
    assert_eq!(proc.grid.selected_text().as_deref(), Some("abcdefghijklmno\nvisit"));

    // Incremental regex search
    proc.grid.run_search(r"https://\S+");
    assert_eq!(proc.grid.search.matches.len(), 1);
    assert_eq!(proc.grid.search.current().unwrap().start_col, 6);
}

#[test]
fn multi_tab_splits_focus_navigation_zoom_and_gpu_batch_render() {
    let cfg = TerminalConfig::default();
    let theme = ThemeTokens::default();
    let mut mgr = TabManager::new(cfg.clone(), theme.clone(), 80, 24);

    // Feed CWD into pane 1, split vertically -> pane 2 inherits CWD
    mgr.active_pane_mut()
        .unwrap()
        .feed_bytes(b"\x1b]7;file://localhost/srv/code\x07cargo test --workspace\r\n", true);
    let p2 = mgr.split_focused(SplitAxis::Vertical, 40, 24).unwrap();
    assert_eq!(mgr.active_pane().unwrap().id, p2);
    assert_eq!(mgr.active_pane().unwrap().working_dir(), Some("/srv/code"));

    let viewport = Rect::new(0.0, 0.0, 1280.0, 720.0);
    // Navigate back left to pane 1
    let left_id = mgr.focus_direction(viewport, PaneDirection::Left).unwrap();
    assert_eq!(left_id, 1);

    // Zoom toggle expands active pane to full viewport
    assert!(mgr.toggle_zoom());
    let (rects, divs) = mgr.active_tab().unwrap().layout(viewport, 2.0);
    assert_eq!(rects.len(), 1);
    assert!(divs.is_empty());
    assert!(!mgr.toggle_zoom());
    let (rects2, divs2) = mgr.active_tab().unwrap().layout(viewport, 2.0);
    assert_eq!(rects2.len(), 2);
    assert_eq!(divs2.len(), 1);

    // Compile GPU draw batch from pane 1
    let mut renderer = TermGpuRenderer::new(theme);
    let pane = mgr.active_pane().unwrap();
    let frame = renderer.build_frame(&pane.processor.grid, viewport, &cfg, 1.0 / 60.0, true);
    assert!(!frame.bg_instances.is_empty());
    assert!(frame.glyph_instances.len() >= 20);
    assert!(frame.cursor.is_some());
    assert!(renderer.shader_wgsl.contains("@fragment"));
    assert!(renderer.deco_shader_wgsl.contains("fs_deco"));
}
