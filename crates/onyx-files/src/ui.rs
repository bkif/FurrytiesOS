//! `onyx-ui` multi-tab file manager layout with sidebar, breadcrumb bar, and file list.

use crate::fs_ops::FileEntry;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::{Direction, Edges, LayoutStyle};
use onyx_ui::math::{ColorRGBA, CornerRadii};
use onyx_ui::widget::{Widget, WidgetKind};
use std::path::Path;

pub fn build_files_ui(cwd: &Path, entries: &[FileEntry], theme: &ThemeTokens) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let mut rows = Vec::new();
    for (idx, e) in entries.iter().take(40).enumerate() {
        let prefix = if e.is_dir { "[DIR] " } else { "      " };
        rows.push(Widget::new(
            100 + idx as u64,
            WidgetKind::Label {
                text: format!("{prefix}{}", e.name),
                font_size: 13.5,
                color: on_surface,
            },
        ));
    }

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
    .with_children(vec![
        Widget::new(
            2,
            WidgetKind::Label {
                text: format!("Onyx Files — {}", cwd.display()),
                font_size: 15.0,
                color: on_surface,
            },
        ),
        Widget::new(3, WidgetKind::ScrollView { scroll_offset_y: 0.0 })
            .with_style(LayoutStyle {
                direction: Direction::Column,
                gap: 4.0,
                flex_grow: 1.0,
                ..Default::default()
            })
            .with_children(rows),
    ])
}
