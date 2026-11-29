//! Liquid Glass `furryties-ui` IDE workbench layout for `furryties-code`.
//!
//! Renders Explorer sidebar, multi-tab header, syntax-highlighted editor viewport
//! with diagnostic gutter, completion popup, bottom Problems/Terminal dock,
//! status bar, and explicit `Loading`/`Empty`/`Error` states.

use crate::lsp::LspSeverity;
use crate::syntax::token_color;
use crate::workspace::{DockTab, EditorWorkspace};
use furryties_ipc::app_types::ServiceState;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Builds the complete `furryties-code` Liquid Glass workbench widget tree.
pub fn build_ide_ui(ws: &EditorWorkspace, theme: &ThemeTokens, visible_lines: usize) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    // 1. Left Explorer Sidebar
    let mut sidebar_children = vec![Widget::new(
        100,
        WidgetKind::Label {
            text: format!(
                "EXPLORER — {}",
                ws.root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace")
            ),
            font_size: 12.5,
            color: primary,
        },
    )];
    let tree_rows = ws.file_tree.visible_rows(28);
    if tree_rows.is_empty() {
        sidebar_children.push(Widget::new(
            101,
            WidgetKind::Label {
                text: "Empty workspace folder".into(),
                font_size: 12.0,
                color: muted,
            },
        ));
    } else {
        for (idx, row) in tree_rows.iter().enumerate() {
            let indent = "  ".repeat(row.depth);
            let glyph = if row.is_dir {
                if row.expanded { "▾ " } else { "▸ " }
            } else {
                "  "
            };
            sidebar_children.push(Widget::new(
                110 + idx as u64,
                WidgetKind::Label {
                    text: format!("{indent}{glyph}{}", row.display_name),
                    font_size: 12.0,
                    color: if row.is_dir { on_surface } else { muted },
                },
            ));
        }
    }

    let sidebar = Widget::new(
        10,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(10.0),
        gap: 4.0,
        ..Default::default()
    })
    .with_children(sidebar_children);

    // 2. Editor Tab Bar + Viewport
    let mut tab_widgets = Vec::new();
    for (idx, tab) in ws.tabs.iter().enumerate() {
        let dirty = if tab.buffer.dirty { " ●" } else { "" };
        let active_mark = if idx == ws.active_tab { "▸ " } else { "" };
        tab_widgets.push(Widget::new(
            210 + idx as u64,
            WidgetKind::Button {
                label: format!("{active_mark}{}{dirty}", tab.title),
                action_id: format!("code.tab.{idx}"),
                radii: CornerRadii::PILL,
            },
        ));
    }
    let tab_bar = Widget::new(
        20,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Row,
        padding: Edges::all(6.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(tab_widgets);

    let mut editor_lines_widgets = Vec::new();
    match &ws.state {
        ServiceState::Loading => {
            editor_lines_widgets.push(Widget::new(
                300,
                WidgetKind::Label {
                    text: "Loading workspace and initializing language server...".into(),
                    font_size: 13.5,
                    color: primary,
                },
            ));
        }
        ServiceState::Error(msg) => {
            editor_lines_widgets.push(Widget::new(
                301,
                WidgetKind::Label {
                    text: format!("Editor Error: {msg}"),
                    font_size: 13.5,
                    color: error,
                },
            ));
        }
        ServiceState::Empty => {
            editor_lines_widgets.push(Widget::new(
                302,
                WidgetKind::Label {
                    text: "Furryties Code — Open a file from Explorer or press Ctrl+P for Quick Open.".into(),
                    font_size: 14.0,
                    color: muted,
                },
            ));
        }
        ServiceState::Ready(()) | ServiceState::HardwareFallback { .. } => {
            if let Some(tab) = ws.current_tab() {
                let start = tab.scroll_top_line;
                let end = (start + visible_lines).min(tab.buffer.len_lines());
                let (caret_line, _) = tab.buffer.byte_to_line_col(tab.cursors.primary().head);

                for line_idx in start..end {
                    let text = tab.buffer.line(line_idx).unwrap_or_default();
                    let gutter = tab
                        .buffer
                        .path
                        .as_deref()
                        .and_then(|p| ws.lsp.diagnostics.line_severity(p, line_idx as u32))
                        .map(|s| s.gutter_glyph())
                        .unwrap_or(" ");

                    let line_tokens = tab.syntax.tokens_for_line(line_idx);
                    let dominant_color = line_tokens
                        .first()
                        .map(|tok| token_color(tok.kind, theme))
                        .unwrap_or(on_surface);
                    let color = if line_idx == caret_line {
                        primary
                    } else {
                        dominant_color
                    };

                    editor_lines_widgets.push(Widget::new(
                        400 + (line_idx - start) as u64,
                        WidgetKind::Label {
                            text: format!("{gutter} {:>4} │ {text}", line_idx + 1),
                            font_size: 12.5,
                            color,
                        },
                    ));
                }

                // Inline completion popup preview if active
                if !ws.active_completions.is_empty() {
                    let comp_rows: Vec<Widget> = ws
                        .active_completions
                        .iter()
                        .take(6)
                        .enumerate()
                        .map(|(i, item)| {
                            Widget::new(
                                800 + i as u64,
                                WidgetKind::Label {
                                    text: format!(
                                        "[{}] {}  {}",
                                        item.kind.icon(),
                                        item.label,
                                        item.detail.as_deref().unwrap_or("")
                                    ),
                                    font_size: 11.5,
                                    color: tertiary,
                                },
                            )
                        })
                        .collect();
                    editor_lines_widgets.push(
                        Widget::new(
                            790,
                            WidgetKind::GlassPanel {
                                radii: CornerRadii::CARD,
                                tint_override: None,
                            },
                        )
                        .with_style(LayoutStyle {
                            direction: Direction::Column,
                            padding: Edges::all(8.0),
                            gap: 3.0,
                            ..Default::default()
                        })
                        .with_children(comp_rows),
                    );
                }
            }
        }
    }

    let editor_pane = Widget::new(
        30,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(12.0),
        gap: 3.0,
        ..Default::default()
    })
    .with_children(editor_lines_widgets);

    // 3. Bottom Problems / Output / Terminal Dock
    let mut dock_children = vec![Widget::new(
        901,
        WidgetKind::Label {
            text: format!("DOCK — {}", ws.dock.active_tab.label()),
            font_size: 12.0,
            color: primary,
        },
    )];
    match ws.dock.active_tab {
        DockTab::Problems => {
            let diags = ws.lsp.diagnostics.all_entries();
            if diags.is_empty() {
                dock_children.push(Widget::new(
                    905,
                    WidgetKind::Label {
                        text: "No LSP diagnostics reported.".into(),
                        font_size: 11.5,
                        color: muted,
                    },
                ));
            } else {
                for (i, (path, d)) in diags.iter().take(6).enumerate() {
                    let col = if d.severity == LspSeverity::Error {
                        error
                    } else {
                        tertiary
                    };
                    dock_children.push(Widget::new(
                        910 + i as u64,
                        WidgetKind::Label {
                            text: format!(
                                "{} {}:{}:{} — {}",
                                d.severity.gutter_glyph(),
                                path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                                d.range.start.line + 1,
                                d.range.start.character + 1,
                                d.message
                            ),
                            font_size: 11.5,
                            color: col,
                        },
                    ));
                }
            }
        }
        DockTab::Output => {
            for (i, line) in ws.dock.output_tail(6).into_iter().enumerate() {
                dock_children.push(Widget::new(
                    920 + i as u64,
                    WidgetKind::Label {
                        text: line.to_string(),
                        font_size: 11.5,
                        color: muted,
                    },
                ));
            }
        }
        DockTab::Terminal => {
            for (i, line) in ws.dock.terminal_tail(6).into_iter().enumerate() {
                dock_children.push(Widget::new(
                    930 + i as u64,
                    WidgetKind::Label {
                        text: line.to_string(),
                        font_size: 11.5,
                        color: on_surface,
                    },
                ));
            }
        }
    }
    let dock = Widget::new(
        40,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(8.0),
        gap: 3.0,
        ..Default::default()
    })
    .with_children(dock_children);

    // 4. Status Bar
    let (errs, warns) = ws.lsp.diagnostics.totals();
    let status_text = if let Some(tab) = ws.current_tab() {
        let (l, c) = tab.buffer.byte_to_line_col(tab.cursors.primary().head);
        format!(
            "{}  •  Ln {}, Col {}  •  Cursors: {}  •  {}  •  LSP {:?}  •  E:{} W:{}",
            tab.syntax.language.display_name(),
            l + 1,
            c + 1,
            tab.cursors.selections().len(),
            tab.buffer.line_ending.label(),
            ws.lsp.lifecycle,
            errs,
            warns,
        )
    } else {
        format!(
            "Furryties Code  •  Files: {}  •  E:{} W:{}",
            ws.file_tree.all_files.len(),
            errs,
            warns
        )
    };
    let status_bar = Widget::new(
        50,
        WidgetKind::Label {
            text: ws.status_message.clone().unwrap_or(status_text),
            font_size: 11.5,
            color: muted,
        },
    );

    let main_col = Widget::new(
        15,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(6.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(vec![tab_bar, editor_pane, dock, status_bar]);

    Widget::new(
        1,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Row,
        padding: Edges::all(10.0),
        gap: 10.0,
        ..Default::default()
    })
    .with_children(vec![sidebar, main_col])
}
