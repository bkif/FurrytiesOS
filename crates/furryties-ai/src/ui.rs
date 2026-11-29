//! Liquid Glass `furryties-ui` AI Assistant drawer & chat window featuring model selector,
//! live streaming transcript, RAG workspace citations, pending tool-call approval cards,
//! tokens/sec status bar, and explicit `Loading`/`Empty`/`Error`/`HardwareFallback` states.

use crate::actions::PendingToolAction;
use crate::context::{ConversationMemory, RagSnippet};
use furryties_ipc::app_types::{AiModelInfo, AiRole, ServiceState};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Live UI presentation state for `furryties-ai`.
#[derive(Debug, Clone)]
pub struct AiUiState {
    pub active_model: String,
    pub available_models: Vec<AiModelInfo>,
    pub prompt_draft: String,
    pub streaming_reply: Option<String>,
    pub last_tokens_per_sec: Option<f32>,
    pub active_citations: Vec<RagSnippet>,
    pub service_state: ServiceState<()>,
}

impl Default for AiUiState {
    fn default() -> Self {
        Self {
            active_model: "qwen2.5-coder:7b".to_string(),
            available_models: Vec::new(),
            prompt_draft: String::new(),
            streaming_reply: None,
            last_tokens_per_sec: None,
            active_citations: Vec::new(),
            service_state: ServiceState::Empty,
        }
    }
}

/// Builds the complete Liquid Glass `furryties-ai` assistant drawer widget tree.
pub fn build_ai_ui(
    memory: &ConversationMemory,
    pending_actions: &[PendingToolAction],
    ui: &AiUiState,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);

    let tps_label = ui
        .last_tokens_per_sec
        .map(|v| format!("  •  {v:.1} tok/s"))
        .unwrap_or_default();

    let mut root_children = vec![
        Widget::new(
            10,
            WidgetKind::Label {
                text: format!(
                    "Furryties AI (Local Ollama)  •  Model: {}  •  Context: {}/{} tok{}",
                    ui.active_model,
                    memory.total_tokens(),
                    memory.token_budget,
                    tps_label
                ),
                font_size: 15.5,
                color: on_surface,
            },
        ),
    ];

    // Model selector strip
    if !ui.available_models.is_empty() {
        let model_btns: Vec<Widget> = ui
            .available_models
            .iter()
            .take(5)
            .enumerate()
            .map(|(idx, m)| {
                let mark = if m.name == ui.active_model { "• " } else { "" };
                Widget::new(
                    20 + idx as u64,
                    WidgetKind::Button {
                        label: format!("{mark}{} ({})", m.name, m.parameter_size),
                        action_id: format!("ai.select_model.{}", m.name),
                        radii: CornerRadii::PILL,
                    },
                )
            })
            .collect();
        root_children.push(
            Widget::new(
                15,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::PILL,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Row,
                padding: Edges::all(5.0),
                gap: 6.0,
                ..Default::default()
            })
            .with_children(model_btns),
        );
    }

    // Explicit ServiceState banner (Loading / Empty / Error / Offline Fallback)
    match &ui.service_state {
        ServiceState::Loading => {
            root_children.push(Widget::new(
                40,
                WidgetKind::Label {
                    text: "Connecting to local Ollama runtime (127.0.0.1:11434) and streaming tokens...".into(),
                    font_size: 12.5,
                    color: primary,
                },
            ));
        }
        ServiceState::Empty => {
            root_children.push(Widget::new(
                41,
                WidgetKind::Label {
                    text: "Ask Furryties AI anything about your system, Rust workspace, or packages.".into(),
                    font_size: 12.5,
                    color: muted,
                },
            ));
        }
        ServiceState::Error(msg) => {
            root_children.push(Widget::new(
                42,
                WidgetKind::Label {
                    text: format!("Ollama Error: {msg}"),
                    font_size: 12.5,
                    color: error,
                },
            ));
        }
        ServiceState::HardwareFallback { reason, .. } => {
            root_children.push(Widget::new(
                43,
                WidgetKind::Label {
                    text: format!("Offline Mode: {reason} — RAG search & tool inspection remain available."),
                    font_size: 12.0,
                    color: tertiary,
                },
            ));
        }
        ServiceState::Ready(()) => {}
    }

    // Chat transcript pane
    let mut chat_children = Vec::new();
    if memory.turns.is_empty() && ui.streaming_reply.is_none() {
        chat_children.push(Widget::new(
            100,
            WidgetKind::Label {
                text: "No messages in this session yet. Press Super+A or type below to start.".into(),
                font_size: 12.5,
                color: muted,
            },
        ));
    } else {
        for (idx, turn) in memory.turns.iter().rev().take(12).rev().enumerate() {
            let (prefix, col) = match turn.role {
                AiRole::User => ("You", primary),
                AiRole::Assistant => ("Furryties AI", on_surface),
                AiRole::Tool => ("Tool", tertiary),
                AiRole::System => ("System", muted),
            };
            let preview: String = turn.content.chars().take(240).collect();
            chat_children.push(Widget::new(
                110 + idx as u64,
                WidgetKind::Label {
                    text: format!("[{prefix}] {preview}"),
                    font_size: 12.5,
                    color: col,
                },
            ));
        }
        if let Some(ref partial) = ui.streaming_reply {
            chat_children.push(Widget::new(
                199,
                WidgetKind::Label {
                    text: format!("[Furryties AI • streaming] {partial}▌"),
                    font_size: 12.5,
                    color: primary,
                },
            ));
        }
    }

    root_children.push(
        Widget::new(
            105,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(10.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(chat_children),
    );

    // RAG citations strip when workspace context is attached
    if !ui.active_citations.is_empty() {
        let mut cite_children = vec![Widget::new(
            300,
            WidgetKind::Label {
                text: format!(
                    "Workspace RAG Context ({} citation(s)):",
                    ui.active_citations.len()
                ),
                font_size: 12.0,
                color: primary,
            },
        )];
        for (idx, c) in ui.active_citations.iter().take(4).enumerate() {
            cite_children.push(Widget::new(
                310 + idx as u64,
                WidgetKind::Label {
                    text: format!(
                        "  [{}] {}:L{}-L{} (BM25 {:.2})",
                        idx + 1,
                        c.path.display(),
                        c.start_line,
                        c.end_line,
                        c.score
                    ),
                    font_size: 11.5,
                    color: muted,
                },
            ));
        }
        root_children.push(
            Widget::new(
                305,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::CARD,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(8.0),
                gap: 4.0,
                ..Default::default()
            })
            .with_children(cite_children),
        );
    }

    // Pending tool-call confirmation cards (explicit Approve / Deny)
    for (idx, pending) in pending_actions.iter().take(3).enumerate() {
        let base_id = 400 + (idx as u64) * 10;
        root_children.push(
            Widget::new(
                base_id,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::CARD,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(10.0),
                gap: 6.0,
                ..Default::default()
            })
            .with_children(vec![
                Widget::new(
                    base_id + 1,
                    WidgetKind::Label {
                        text: format!(
                            "Tool Confirmation Required: {} — {}",
                            pending.verdict.tool, pending.verdict.summary
                        ),
                        font_size: 12.5,
                        color: tertiary,
                    },
                ),
                Widget::new(
                    base_id + 2,
                    WidgetKind::Label {
                        text: pending.verdict.rationale.clone(),
                        font_size: 11.5,
                        color: muted,
                    },
                ),
                Widget::new(
                    base_id + 3,
                    WidgetKind::GlassPanel {
                        radii: CornerRadii::PILL,
                        tint_override: None,
                    },
                )
                .with_style(LayoutStyle {
                    direction: Direction::Row,
                    padding: Edges::all(4.0),
                    gap: 8.0,
                    ..Default::default()
                })
                .with_children(vec![
                    Widget::new(
                        base_id + 4,
                        WidgetKind::Button {
                            label: "Approve Action".into(),
                            action_id: format!("ai.tool.approve.{}", pending.id),
                            radii: CornerRadii::PILL,
                        },
                    ),
                    Widget::new(
                        base_id + 5,
                        WidgetKind::Button {
                            label: "Deny".into(),
                            action_id: format!("ai.tool.deny.{}", pending.id),
                            radii: CornerRadii::PILL,
                        },
                    ),
                ]),
            ]),
        );
    }

    // Prompt input bar
    root_children.push(
        Widget::new(
            500,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(6.0),
            gap: 8.0,
            ..Default::default()
        })
        .with_children(vec![
            Widget::new(
                501,
                WidgetKind::TextInput {
                    value: ui.prompt_draft.clone(),
                    placeholder: "Ask Furryties AI or request a system action...".into(),
                    cursor: ui.prompt_draft.len(),
                    password: false,
                },
            ),
            Widget::new(
                502,
                WidgetKind::Button {
                    label: "Send".into(),
                    action_id: "ai.prompt.send".into(),
                    radii: CornerRadii::PILL,
                },
            ),
        ]),
    );

    Widget::new(
        1,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(14.0),
        gap: 8.0,
        ..Default::default()
    })
    .with_children(root_children)
}
