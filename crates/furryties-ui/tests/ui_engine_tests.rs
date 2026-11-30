//! Comprehensive integration tests for the `furryties-ui` Liquid Glass UI Engine.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::color::{blend_source_over, contrast_ratio, lerp_oklab, LiquidGlassMaterial};
use furryties_ui::easing::{CubicBezier, SpringRect};
use furryties_ui::flex_engine::{FlexStyle, LayoutTree};
use furryties_ui::geometry::{RoundedRect, Transform2D};
use furryties_ui::input_system::{FocusRing, HitTarget, HitTestScene, KeyChord, PointerCapture, ShortcutRegistry};
use furryties_ui::layout::{AlignItems, Direction, Edges};
use furryties_ui::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use furryties_ui::physics::SpringConfig;
use furryties_ui::renderer::batch::GpuDrawBatch;
use furryties_ui::renderer::kawase::{DualKawasePlanner, KawaseDirection};
use furryties_ui::text_engine::TextShaper;
use furryties_ui::widget::InteractiveState;
use furryties_ui::widgets::button::{ButtonVariant, ButtonWidget};
use furryties_ui::widgets::glass_panel::GlassPanelWidget;
use furryties_ui::widgets::modal::ModalWidget;
use furryties_ui::widgets::progress::{ProgressMode, ProgressWidget};
use furryties_ui::widgets::scroll_view::ScrollViewWidget;
use furryties_ui::widgets::slider::SliderWidget;
use furryties_ui::widgets::sparkline::SparklineWidget;
use furryties_ui::widgets::text_input::TextInputWidget;
use furryties_ui::widgets::toggle::ToggleWidget;
use furryties_ui::widgets::{StatefulWidget, WidgetContext};

#[test]
fn flex_tree_solves_grow_and_shrink_with_dirty_flags() {
    let mut tree = LayoutTree::new();
    let root = tree.add_node(
        FlexStyle {
            direction: Direction::Row,
            padding: Edges::all(10.0),
            gap: 10.0,
            align_items: AlignItems::Stretch,
            ..Default::default()
        },
        Vec2::ZERO,
    );
    let left = tree.add_node(
        FlexStyle {
            width: Some(120.0),
            ..Default::default()
        },
        Vec2::new(120.0, 40.0),
    );
    let right = tree.add_node(
        FlexStyle {
            flex_grow: 1.0,
            ..Default::default()
        },
        Vec2::new(0.0, 40.0),
    );
    tree.add_child(root, left);
    tree.add_child(root, right);

    tree.compute(root, Rect::new(0.0, 0.0, 500.0, 100.0), false);
    assert_eq!(tree.rect(left).width, 120.0);
    assert_eq!(tree.rect(right).width, 350.0);
    assert_eq!(tree.rect(right).height, 80.0);
}

#[test]
fn z_index_sdf_hit_testing_and_modal_focus_trap() {
    let mut scene = HitTestScene::new();
    scene.push(HitTarget {
        id: 1,
        z_index: 0,
        shape: RoundedRect::uniform(Rect::new(0.0, 0.0, 200.0, 200.0), 14.0),
        blocks_pointer: true,
    });
    scene.push(HitTarget {
        id: 2,
        z_index: 10,
        shape: RoundedRect::uniform(Rect::new(50.0, 50.0, 100.0, 100.0), 20.0),
        blocks_pointer: true,
    });

    assert_eq!(scene.hit_test(Vec2::new(100.0, 100.0)), Some(2));
    assert_eq!(scene.hit_test(Vec2::new(20.0, 20.0)), Some(1));
    assert_eq!(scene.hit_test(Vec2::new(1.0, 1.0)), None);

    let mut ring = FocusRing::new();
    ring.set_order(vec![1, 2, 3, 4]);
    ring.set_focus_trap(Some(vec![3, 4]));
    assert_eq!(ring.focused(), Some(3));
    assert_eq!(ring.step(false), Some(4));
    assert_eq!(ring.step(false), Some(3));

    let mut cap = PointerCapture::default();
    cap.begin(2, Vec2::new(10.0, 10.0));
    assert_eq!(cap.update(Vec2::new(25.0, 15.0)), Vec2::new(15.0, 5.0));
    assert_eq!(cap.end(), Some(2));

    let mut shortcuts = ShortcutRegistry::default();
    let chord = KeyChord {
        ctrl: true,
        shift: false,
        alt: false,
        key: "k".into(),
    };
    shortcuts.bind(chord.clone(), "launcher.open");
    assert_eq!(shortcuts.resolve(&chord), Some("launcher.open"));
}

#[test]
fn dual_kawase_planner_and_gpu_batch_bytes() {
    let planner = DualKawasePlanner::new(1920, 1080, 4, 18.0);
    assert_eq!(planner.passes.len(), 8);
    assert_eq!(planner.passes[0].direction, KawaseDirection::Downsample);
    assert_eq!(planner.passes[7].direction, KawaseDirection::Upsample);

    let viewport = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let mut batch = GpuDrawBatch::new(viewport);
    batch.push_glass(
        Rect::new(16.0, 16.0, 380.0, 420.0),
        CornerRadii::CARD,
        LiquidGlassMaterial::OBSIDIAN.to_uniforms(),
        1.0,
    );
    batch.push_quad(
        Rect::new(32.0, 32.0, 120.0, 36.0),
        CornerRadii::PILL,
        ColorRGBA::WHITE,
        1.0,
        2.0,
    );
    assert!(!batch.glass_bytes().is_empty());
    assert!(!batch.quad_bytes().is_empty());
}

#[test]
fn text_shaper_wraps_truncates_and_hit_tests() {
    let shaper = TextShaper::new(14.0);
    let shaped = shaper.shape("FurrytiesOS Liquid Glass compositor and shell", 120.0, Some(2));
    assert_eq!(shaped.lines.len(), 2);
    assert!(shaped.lines[1].text.ends_with('…'));
    assert_eq!(shaper.hit_test_char_index("Furryties", 0.0), 0);
    assert_eq!(shaper.hit_test_char_index("Furryties", 500.0), 9);
}

#[test]
fn stateful_widgets_update_and_paint_cleanly() {
    let theme = ThemeTokens::default();
    let ctx = WidgetContext {
        theme: &theme,
        dt: 1.0 / 60.0,
        dpi_scale: 1.0,
    };
    let mut batch = GpuDrawBatch::new(Rect::new(0.0, 0.0, 1280.0, 720.0));

    let panel = GlassPanelWidget::card(1);
    panel.paint(Rect::new(0.0, 0.0, 400.0, 300.0), &ctx, &mut batch, 0.0);

    let mut btn = ButtonWidget::new(2, "Apply", ButtonVariant::Primary);
    btn.set_state(InteractiveState::Active);
    let resp = btn.set_state(InteractiveState::Hover);
    assert!(resp.clicked);
    btn.update(ctx.dt);
    btn.paint(Rect::new(16.0, 16.0, 100.0, 36.0), &ctx, &mut batch, 1.0);

    let mut slider = SliderWidget::new(3, 0.0, 100.0, 25.0);
    slider.step = Some(5.0);
    let sresp = slider.set_from_pointer(Rect::new(0.0, 0.0, 200.0, 24.0), Vec2::new(100.0, 12.0));
    assert!(sresp.changed);
    assert_eq!(slider.value, 50.0);
    slider.update(ctx.dt);
    slider.paint(Rect::new(0.0, 0.0, 200.0, 24.0), &ctx, &mut batch, 1.0);

    let mut toggle = ToggleWidget::new(4, false);
    assert!(toggle.toggle().changed);
    assert!(toggle.checked);
    toggle.update(ctx.dt);
    toggle.paint(Rect::new(0.0, 0.0, 44.0, 24.0), &ctx, &mut batch, 1.0);

    let mut prog = ProgressWidget::new(5, ProgressMode::CircularRing, 0.5);
    prog.set_progress(0.75);
    prog.update(ctx.dt);
    assert!(prog.sample_ring_arc(Vec2::new(50.0, 50.0), 30.0, 24).len() > 2);
    prog.paint(Rect::new(0.0, 0.0, 120.0, 8.0), &ctx, &mut batch, 1.0);

    let mut spark = SparklineWidget::new(6, 16);
    for v in [10.0, 40.0, 25.0, 80.0] {
        spark.push(v);
    }
    let st = spark.stats().unwrap();
    assert_eq!(st.min, 10.0);
    assert_eq!(st.max, 80.0);
    spark.paint(Rect::new(0.0, 0.0, 100.0, 30.0), &ctx, &mut batch, 1.0);

    let mut scroll = ScrollViewWidget::new(7, 200.0, 800.0);
    scroll.apply_wheel_delta(20.0);
    scroll.update(0.1);
    assert!(scroll.offset_y > 0.0);
    scroll.paint(Rect::new(0.0, 0.0, 300.0, 200.0), &ctx, &mut batch, 1.0);

    let mut input = TextInputWidget::new(8, "Search...");
    input.insert_char('O');
    input.insert_char('k');
    input.select_all();
    assert_eq!(input.selected_text(), Some("Ok"));
    input.backspace();
    assert_eq!(input.value, "");
    input.paint(Rect::new(0.0, 0.0, 200.0, 36.0), &ctx, &mut batch, 1.0);

    let mut modal = ModalWidget::new(9);
    modal.set_open(true);
    for _ in 0..30 {
        modal.update(ctx.dt);
    }
    modal.paint(Rect::new(0.0, 0.0, 1280.0, 720.0), &ctx, &mut batch, 10.0);
    assert!(modal.on_escape().dismissed);

    // Extra color & easing checks
    let _ = blend_source_over(ColorRGBA::new(1.0, 0.0, 0.0, 0.5), ColorRGBA::BLACK);
    let _ = lerp_oklab(ColorRGBA::BLACK, ColorRGBA::WHITE, 0.5);
    assert!(contrast_ratio(ColorRGBA::WHITE, ColorRGBA::BLACK) > 20.0);
    assert!(CubicBezier::EASE_EMPHASIZED.eval(0.5) > 0.0);
    let mut sr = SpringRect::new(Rect::ZERO, SpringConfig::SNAPPY);
    sr.set_target(Rect::new(10.0, 20.0, 100.0, 50.0));
    sr.step(0.1);
    let _ = Transform2D::IDENTITY;
}
