//! Integration tests for `furryties-ui` Flexbox layout, spring physics, input hit-testing,
//! and Liquid Glass draw batching.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::input::{InputEvent, InputState, UiAction};
use furryties_ui::layout::{compute_layout, AlignItems, Direction, Edges, JustifyContent, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use furryties_ui::physics::{Spring1D, Spring2D, SpringConfig};
use furryties_ui::renderer::pipeline::{DrawCommand, RenderBatch};
use furryties_ui::widget::{InteractiveState, Widget, WidgetKind};

#[test]
fn spring_2d_and_overdamped_1d_converge_cleanly() {
    let mut s2 = Spring2D::new(Vec2::ZERO, SpringConfig::FLUID);
    s2.set_target(Vec2::new(640.0, 360.0));
    for _ in 0..240 {
        s2.step(1.0 / 60.0);
    }
    assert!(s2.is_at_rest());
    assert!((s2.value().x - 640.0).abs() < 0.05);

    let mut over = Spring1D::new(
        0.0,
        SpringConfig {
            stiffness: 300.0,
            damping_ratio: 1.4,
            rest_epsilon: 0.01,
        },
    );
    over.set_target(1.0);
    for _ in 0..240 {
        over.step(1.0 / 60.0);
    }
    assert!(over.is_at_rest());
}

#[test]
fn pointer_click_and_tab_focus_cycle_update_widget_states() {
    let mut root = Widget::new(
        1,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Row,
        padding: Edges::all(12.0),
        gap: 12.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Start,
        ..Default::default()
    })
    .with_children(vec![
        Widget::new(
            2,
            WidgetKind::Button {
                label: "First".into(),
                action_id: "first".into(),
                radii: CornerRadii::PILL,
            },
        ),
        Widget::new(
            3,
            WidgetKind::Button {
                label: "Second".into(),
                action_id: "second".into(),
                radii: CornerRadii::PILL,
            },
        ),
    ]);

    let layout = compute_layout(&root.to_layout_node(), Rect::new(0.0, 0.0, 400.0, 80.0));
    let mut input = InputState::new();

    let tab1 = input.dispatch(InputEvent::KeyTab { reverse: false }, &mut root, &layout);
    assert_eq!(tab1, Some(UiAction::FocusChanged(Some(2))));
    assert_eq!(root.children[0].state, InteractiveState::FocusVisible);

    let tab2 = input.dispatch(InputEvent::KeyTab { reverse: false }, &mut root, &layout);
    assert_eq!(tab2, Some(UiAction::FocusChanged(Some(3))));
    assert_eq!(root.children[1].state, InteractiveState::FocusVisible);

    let act = input.dispatch(InputEvent::KeyActivate, &mut root, &layout);
    assert_eq!(act, Some(UiAction::Clicked(3)));

    let mut batch = RenderBatch::new();
    batch.emit_tree(&root, &layout, &ThemeTokens::default());
    assert!(batch
        .commands
        .iter()
        .any(|c| matches!(c, DrawCommand::GlassPanel { .. })));
    let _ = ColorRGBA::from_hex("#D0BCFF", 1.0);
}
