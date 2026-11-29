//! Comprehensive integration tests for `furryties-ui` advanced engines and widgets:
//! - SDF atlas guillotine packing, EDT distance fields, dirty rects, and LRU eviction
//! - GLSL/WGSL effect shader integrity & RenderGraph topological scheduling + aliasing
//! - 2D CSS-Grid layout with Fixed/Fr/MinMax/Auto tracks and cell spans
//! - VirtualList O(log N) lookup, variable heights, inertial scroll, and selection
//! - Accessibility tree diffing, focus traps, and live-region announcements
//! - ContextMenu, TabBar, ToastStack, TreeView, ColorPicker, TelemetryChart,
//!   TooltipController, CommandPalette, and DataTable

use furryties_ipc::types::ThemeTokens;
use furryties_ui::a11y::{A11yNode, A11yPreferences, A11yRole, A11yState, A11yTree, LivePoliteness};
use furryties_ui::layout_grid::{compute_grid_layout, GridItem, GridPlacement, GridStyle, TrackSize};
use furryties_ui::math::{ColorRGBA, Rect, Vec2};
use furryties_ui::renderer::batch::GpuDrawBatch;
use furryties_ui::renderer::effects::{
    RenderGraph, GLSL_ANALYTIC_SHADOW_FRAG, GLSL_FROSTED_GLASS_NOISE_FRAG,
    GLSL_GRADIENT_BORDER_FRAG, GLSL_SDF_GLYPH_FRAG, WGSL_LIQUID_GLASS_PANEL,
};
use furryties_ui::renderer::sdf_atlas::{compute_sdf_field, AtlasKey, SdfAtlas};
use furryties_ui::virtual_list::{ScrollAlign, VirtualListState};
use furryties_ui::widgets::chart::{downsample_lttb, ChartKind, ChartSeries, TelemetryChart};
use furryties_ui::widgets::color_picker::{hsv_to_rgba, rgba_to_hsv, ColorPicker};
use furryties_ui::widgets::command_palette::{fuzzy_score, CommandPalette, PaletteCommand};
use furryties_ui::widgets::context_menu::{ContextMenu, MenuEntry};
use furryties_ui::widgets::data_table::{DataTable, SortOrder, TableColumn, TableEvent, TableRow};
use furryties_ui::widgets::tabs::{TabBar, TabBarEvent, TabItem};
use furryties_ui::widgets::toast::{ToastSeverity, ToastStack};
use furryties_ui::widgets::tooltip::{TooltipController, TooltipPlacement, TooltipRequest};
use furryties_ui::widgets::tree_view::{TreeNode, TreeView};
use furryties_ui::widgets::{StatefulWidget, WidgetContext};

#[test]
fn sdf_atlas_packs_glyphs_computes_edt_and_tracks_dirty_rect() {
    let mut atlas = SdfAtlas::new(256, 256, 1);
    let mut mask = vec![0u8; 24 * 24];
    for y in 6..18 {
        for x in 6..18 {
            mask[y * 24 + x] = 255;
        }
    }
    let sdf = compute_sdf_field(&mask, 24, 24, 6.0);
    assert_eq!(sdf.len(), 24 * 24);
    assert!(sdf[12 * 24 + 12] > 180, "center inside square must be > 180");
    assert!(sdf[0] < 80, "corner outside square must be < 80");

    let region = atlas
        .insert_as_sdf(AtlasKey::sdf_icon(42, 24), 24, 24, &mask, 6.0)
        .expect("atlas insert");
    assert_eq!(region.width, 24);
    assert_eq!(region.height, 24);
    assert!(atlas.take_dirty_rect().is_some());
    assert!(atlas.take_dirty_rect().is_none());

    for i in 0..32u32 {
        let k = AtlasKey::glyph(0, i, 16.0, 0);
        atlas.insert(k, 12, 16, &vec![200u8; 12 * 16]).unwrap();
    }
    assert!(atlas.len() >= 33);
    assert!(atlas.occupancy() > 0.05);
}

#[test]
fn render_graph_compiles_kawase_pyramid_and_aliases_targets() {
    assert!(GLSL_ANALYTIC_SHADOW_FRAG.contains("erf_approx"));
    assert!(GLSL_GRADIENT_BORDER_FRAG.contains("sd_rounded_box"));
    assert!(GLSL_SDF_GLYPH_FRAG.contains("u_px_range"));
    assert!(GLSL_FROSTED_GLASS_NOISE_FRAG.contains("interleaved_gradient_noise"));
    assert!(WGSL_LIQUID_GLASS_PANEL.contains("fn fs_main"));

    let graph = RenderGraph::standard_liquid_glass_frame(1920, 1080, 4);
    let plan = graph.compile().expect("valid DAG");
    assert_eq!(plan.execution_order.len(), 9); // 4 down + 3 up + glass + glyphs
    assert_eq!(plan.execution_order[0].name, "pass_kawase_down_1");
    assert_eq!(plan.execution_order.last().unwrap().name, "pass_sdf_glyphs");
    assert!(plan.peak_vram_bytes > 0);
}

#[test]
fn grid_layout_solves_fixed_fr_and_spanning_cells() {
    let style = GridStyle {
        columns: vec![
            TrackSize::Fixed(200.0),
            TrackSize::Fr(1.0),
            TrackSize::Fr(2.0),
        ],
        rows: vec![TrackSize::Fixed(48.0), TrackSize::Fr(1.0)],
        col_gap: 10.0,
        row_gap: 10.0,
        ..GridStyle::default()
    };
    let items = vec![
        GridItem {
            id: 1,
            intrinsic_size: Vec2::new(200.0, 48.0),
            placement: GridPlacement {
                col: Some(0),
                row: Some(0),
                col_span: 3,
                row_span: 1,
            },
        },
        GridItem {
            id: 2,
            intrinsic_size: Vec2::new(100.0, 100.0),
            placement: GridPlacement::default(),
        },
        GridItem {
            id: 3,
            intrinsic_size: Vec2::new(100.0, 100.0),
            placement: GridPlacement::default(),
        },
        GridItem {
            id: 4,
            intrinsic_size: Vec2::new(100.0, 100.0),
            placement: GridPlacement::default(),
        },
    ];

    let res = compute_grid_layout(&style, &items, Rect::new(0.0, 0.0, 820.0, 458.0));
    // Usable width = 820 - 20 gaps = 800; fixed = 200 -> remaining 600 split 1:2 = 200 & 400
    assert!((res.col_widths[0] - 200.0).abs() < 0.1);
    assert!((res.col_widths[1] - 200.0).abs() < 0.1);
    assert!((res.col_widths[2] - 400.0).abs() < 0.1);
    assert!((res.cells[0].rect.width - 820.0).abs() < 0.1);
    assert_eq!(res.cells[1].row, 1);
    assert_eq!(res.cells[1].col, 0);
    assert_eq!(res.cells[3].col, 2);
}

#[test]
fn virtual_list_handles_50k_rows_and_variable_heights() {
    let mut vl = VirtualListState::uniform(50_000, 32.0, 320.0);
    assert_eq!(vl.row_at_offset(0.0), Some(0));
    assert_eq!(vl.row_at_offset(320.0), Some(10));

    vl.set_row_height(5, 96.0);
    assert!((vl.total_content_height() - (50_000.0 * 32.0 + 64.0)).abs() < 1.0);

    vl.scroll_to_index(12_345, ScrollAlign::Center);
    let visible = vl.visible_items(Rect::new(0.0, 0.0, 400.0, 320.0));
    assert!(visible.len() <= 20, "must only emit visible + overscan rows");
    assert!(visible.iter().any(|r| r.index == 12_345));

    vl.move_focus(3, true);
    assert_eq!(vl.selected.len(), 4);
    vl.fling(480.0);
    vl.update(0.1);
    assert!(vl.scroll_velocity < 480.0);
}

#[test]
fn a11y_tree_focus_trap_and_incremental_diff() {
    let mut tree = A11yTree::new(A11yPreferences::default());
    tree.insert_node(A11yNode {
        id: 1,
        parent: None,
        role: A11yRole::Window,
        name: "Furryties Shell".into(),
        description: None,
        bounds: Rect::new(0.0, 0.0, 1920.0, 1080.0),
        state: A11yState::default(),
        focusable: false,
        tab_index: 0,
        live: LivePoliteness::Off,
        children: vec![2, 3],
    });
    tree.insert_node(A11yNode {
        id: 2,
        parent: Some(1),
        role: A11yRole::Button,
        name: "Launcher".into(),
        description: None,
        bounds: Rect::new(10.0, 10.0, 80.0, 32.0),
        state: A11yState::default(),
        focusable: true,
        tab_index: 0,
        live: LivePoliteness::Off,
        children: vec![],
    });
    tree.insert_node(A11yNode {
        id: 3,
        parent: Some(1),
        role: A11yRole::Dialog,
        name: "Modal".into(),
        description: None,
        bounds: Rect::new(400.0, 200.0, 400.0, 300.0),
        state: A11yState::default(),
        focusable: false,
        tab_index: 0,
        live: LivePoliteness::Off,
        children: vec![4, 5],
    });
    for (id, name) in [(4u64, "Cancel"), (5u64, "Confirm")] {
        tree.insert_node(A11yNode {
            id,
            parent: Some(3),
            role: A11yRole::Button,
            name: name.into(),
            description: None,
            bounds: Rect::new(420.0, 440.0, 80.0, 32.0),
            state: A11yState::default(),
            focusable: true,
            tab_index: 0,
            live: LivePoliteness::Off,
            children: vec![],
        });
    }

    tree.set_focus_trap(Some(3));
    assert_eq!(tree.step_focus(true), Some(4));
    assert_eq!(tree.step_focus(true), Some(5));
    assert_eq!(tree.step_focus(true), Some(4)); // wraps inside modal trap

    tree.announce(LivePoliteness::Assertive, "Profile switched to Gaming");
    let diff1 = tree.commit_diff();
    assert_eq!(diff1.added_or_updated.len(), 5);
    assert_eq!(diff1.announcements.len(), 1);

    let diff2 = tree.commit_diff();
    assert!(diff2.added_or_updated.is_empty());
    assert!(diff2.removed_ids.is_empty());
}

#[test]
fn rich_liquid_glass_widgets_update_interact_and_paint() {
    let theme = ThemeTokens::default();
    let ctx = WidgetContext {
        theme: &theme,
        dt: 1.0 / 60.0,
        dpi_scale: 1.0,
    };
    let vp = Rect::new(0.0, 0.0, 1280.0, 800.0);
    let mut batch = GpuDrawBatch::new(vp);

    // 1. ContextMenu
    let mut menu = ContextMenu::new(
        1,
        vec![
            MenuEntry::action("copy", "Copy"),
            MenuEntry::Separator,
            MenuEntry::Submenu {
                id: "more".into(),
                label: "More".into(),
                icon: None,
                children: vec![MenuEntry::action("inspect", "Inspect")],
            },
        ],
    );
    menu.open_at(Vec2::new(1240.0, 780.0));
    menu.update(0.2);
    let clamped = menu.compute_bounds(vp);
    assert!(clamped.x + clamped.width <= vp.width);
    menu.move_highlight(1);
    assert_eq!(menu.highlighted, Some(2)); // skips separator
    assert_eq!(menu.activate_highlighted(vp), None); // opens submenu
    assert!(menu.active_submenu.is_some());
    menu.paint(vp, &ctx, &mut batch, 10.0);

    // 2. TabBar
    let mut tabs = TabBar::new(
        2,
        vec![
            TabItem::new(10, "main.rs"),
            TabItem::new(20, "Cargo.toml"),
            TabItem::new(30, "README.md"),
        ],
    );
    tabs.tabs[0].dirty = true;
    assert_eq!(
        tabs.reorder(2, 0),
        Some(TabBarEvent::Reordered { from: 2, to: 0 })
    );
    tabs.sync_indicator(Rect::new(0.0, 0.0, 600.0, 36.0));
    tabs.update(0.1);
    tabs.paint(Rect::new(0.0, 0.0, 600.0, 36.0), &ctx, &mut batch, 2.0);

    // 3. ToastStack
    let mut toasts = ToastStack::new(3);
    let tid = toasts.push("Update Ready", "FurrytiesOS 2.1", ToastSeverity::Success, 4.0);
    toasts.update(0.1);
    assert_eq!(toasts.active_count(), 1);
    toasts.paint(vp, &ctx, &mut batch, 20.0);
    toasts.dismiss(tid);
    for _ in 0..40 {
        toasts.update(0.05);
    }
    assert_eq!(toasts.active_count(), 0);

    // 4. TreeView
    let mut tree = TreeView::new(
        4,
        vec![TreeNode::branch(
            1,
            "crates",
            "crates",
            vec![
                TreeNode::leaf(2, "furryties-ui", "furryties-ui"),
                TreeNode::leaf(3, "furryties-code", "furryties-code"),
            ],
        )],
    );
    assert_eq!(tree.visible_rows().len(), 3);
    tree.filter_query = "code".into();
    assert_eq!(tree.visible_rows().len(), 2); // parent + matching leaf
    tree.paint(Rect::new(0.0, 0.0, 260.0, 400.0), &ctx, &mut batch, 1.0);

    // 5. ColorPicker
    let mut picker = ColorPicker::new(5, ColorRGBA::from_hex("#6750A4", 1.0));
    let (h, s, v) = rgba_to_hsv(picker.color());
    let rt = hsv_to_rgba(h, s, v, 1.0);
    assert!((rt.r - picker.color().r).abs() < 0.02);
    assert!(picker.set_from_hex("#00B4D8"));
    assert_eq!(picker.to_hex(), "#00B4D8");
    picker.paint(Rect::new(0.0, 0.0, 280.0, 300.0), &ctx, &mut batch, 5.0);

    // 6. TelemetryChart + LTTB
    let mut chart = TelemetryChart::new(6, "CPU Usage", ChartKind::Area);
    let mut series = ChartSeries::new("Total", "%", ColorRGBA::from_hex("#D0BCFF", 1.0));
    for i in 0..300 {
        series.push_capped(((i as f32 * 0.1).sin() * 40.0 + 50.0).clamp(0.0, 100.0), 300);
    }
    assert_eq!(downsample_lttb(&series.samples, 60).len(), 60);
    chart.add_series(series);
    let chart_rect = Rect::new(0.0, 0.0, 480.0, 200.0);
    assert!(chart.inspect_at(Vec2::new(240.0, 100.0), chart_rect).is_some());
    chart.paint(chart_rect, &ctx, &mut batch, 3.0);

    // 7. TooltipController
    let mut tip = TooltipController::new(7);
    tip.hover(TooltipRequest {
        target_id: 99,
        text: "Switch to Gaming Profile".into(),
        shortcut: Some("Super+G".into()),
        anchor_rect: Rect::new(100.0, 4.0, 80.0, 24.0),
        preferred: TooltipPlacement::Top, // must flip to Bottom near y=4
    });
    for _ in 0..30 {
        tip.update(0.03);
    }
    let (_, placement) = tip.solve_rect(tip.active.as_ref().unwrap(), vp);
    assert_eq!(placement, TooltipPlacement::Bottom);
    tip.paint(vp, &ctx, &mut batch, 30.0);

    // 8. CommandPalette
    let mut palette = CommandPalette::new(
        8,
        vec![
            PaletteCommand {
                id: "mode.gaming".into(),
                title: "Switch to Gaming Mode".into(),
                category: "Profiles".into(),
                shortcut: Some("Super+G".into()),
                keywords: vec!["performance".into(), "fps".into()],
            },
            PaletteCommand {
                id: "theme.dark".into(),
                title: "Toggle Dark Mode".into(),
                category: "Appearance".into(),
                shortcut: None,
                keywords: vec!["light".into()],
            },
        ],
    );
    palette.open_palette();
    palette.set_query("gm");
    let res = palette.results();
    assert!(!res.is_empty());
    assert_eq!(palette.commands[res[0].command_index].id, "mode.gaming");
    assert!(fuzzy_score("sgm", "Switch to Gaming Mode").is_some());
    palette.update(0.2);
    palette.paint(vp, &ctx, &mut batch, 40.0);
    assert_eq!(palette.confirm_selected().as_deref(), Some("mode.gaming"));

    // 9. DataTable
    let mut table = DataTable::new(
        9,
        vec![
            TableColumn::new("name", "Process", 180.0),
            TableColumn::new("cpu", "CPU %", 90.0),
        ],
        300.0,
    );
    table.set_rows(vec![
        TableRow {
            id: 101,
            cells: vec!["furryties-compositor".into(), "4.2%".into()],
            numeric_keys: vec![None, Some(4.2)],
        },
        TableRow {
            id: 102,
            cells: vec!["ollama".into(), "68.5%".into()],
            numeric_keys: vec![None, Some(68.5)],
        },
    ]);
    assert_eq!(
        table.toggle_sort(1),
        Some(TableEvent::SortChanged {
            column_index: 1,
            order: SortOrder::Ascending
        })
    );
    assert_eq!(table.row_at_display(0).unwrap().id, 101);
    table.toggle_sort(1); // Descending
    assert_eq!(table.row_at_display(0).unwrap().id, 102);
    table.paint(Rect::new(0.0, 0.0, 400.0, 320.0), &ctx, &mut batch, 4.0);

    assert!(!batch.glass_instances.is_empty());
    assert!(!batch.quad_instances.is_empty());
}
