//! `furryties-ui` Liquid Glass file manager interface: tab bar, sidebar bookmarks &
//! mounts, clickable breadcrumbs, Git-annotated file rows, preview inspector,
//! and status bar with explicit Loading/Empty/Error views.

use crate::bookmarks::BookmarkStore;
use crate::fs_ops::permissions::format_unix_mode;
use crate::fs_ops::{format_human_size, FileEntry};
use crate::preview::FilePreview;
use crate::tabs::{FileTabManager, PaneLoadState};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use std::path::Path;

/// Builds a compact file list widget tree (backward-compatible entrypoint).
pub fn build_files_ui(cwd: &Path, entries: &[FileEntry], theme: &ThemeTokens) -> Widget {
    let mut mgr = FileTabManager::new(cwd.to_path_buf());
    mgr.active_mut().entries = entries.to_vec();
    mgr.active_mut().load_state = if entries.is_empty() {
        PaneLoadState::Empty
    } else {
        PaneLoadState::Ready
    };
    let bookmarks = BookmarkStore::discover();
    build_workspace_ui(&mgr, &bookmarks, None, theme)
}

/// Builds the full multi-tab Liquid Glass Furryties Files layout including sidebar,
/// breadcrumbs, Git badges, preview inspector, and footer telemetry.
pub fn build_workspace_ui(
    tabs: &FileTabManager,
    bookmarks: &BookmarkStore,
    preview: Option<&FilePreview>,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 0.8);
    let error_col = ColorRGBA::from_hex(&theme.error, 1.0);
    let active_tab = tabs.active();

    // 1. Tab bar
    let mut tab_widgets = Vec::new();
    for (idx, tab) in tabs.tabs.iter().enumerate() {
        let marker = if idx == tabs.active_tab { "● " } else { "" };
        tab_widgets.push(Widget::new(
            20 + idx as u64,
            WidgetKind::Button {
                label: format!("{marker}{}", tab.title()),
                action_id: format!("tab:select:{idx}"),
                radii: CornerRadii::PILL,
            },
        ));
    }

    // 2. Breadcrumb + Git branch bar
    let mut crumb_widgets = Vec::new();
    for (idx, seg) in active_tab.breadcrumbs().iter().enumerate() {
        crumb_widgets.push(Widget::new(
            60 + idx as u64,
            WidgetKind::Button {
                label: seg.label.clone(),
                action_id: format!("nav:crumb:{}", seg.path.display()),
                radii: CornerRadii::uniform(8.0),
            },
        ));
    }
    if let Some(git) = &active_tab.git_summary {
        crumb_widgets.push(Widget::new(
            99,
            WidgetKind::Label {
                text: git.branch_badge_text(),
                font_size: 12.0,
                color: ColorRGBA::from_hex(&theme.primary, 1.0),
            },
        ));
    }

    // 3. Sidebar bookmarks + mounted volumes
    let mut sidebar_items = Vec::new();
    for (idx, bm) in bookmarks
        .places
        .iter()
        .chain(bookmarks.user_pins.iter())
        .enumerate()
    {
        sidebar_items.push(Widget::new(
            200 + idx as u64,
            WidgetKind::Button {
                label: bm.label.clone(),
                action_id: format!("nav:bookmark:{}", bm.path.display()),
                radii: CornerRadii::uniform(8.0),
            },
        ));
    }
    for (idx, vol) in bookmarks.mounts.iter().take(6).enumerate() {
        sidebar_items.push(Widget::new(
            260 + idx as u64,
            WidgetKind::Button {
                label: format!("{} ({})", vol.label, vol.fs_type),
                action_id: format!("nav:mount:{}", vol.mount_point.display()),
                radii: CornerRadii::uniform(8.0),
            },
        ));
    }

    let sidebar = Widget::new(
        199,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(10.0),
        gap: 6.0,
        width: Some(210.0),
        ..Default::default()
    })
    .with_children(sidebar_items);

    // 4. File list pane
    let mut rows = Vec::new();
    match &active_tab.load_state {
        PaneLoadState::Loading => {
            rows.push(Widget::new(
                301,
                WidgetKind::Label {
                    text: "Loading directory contents…".into(),
                    font_size: 13.5,
                    color: muted,
                },
            ));
        }
        PaneLoadState::Empty => {
            rows.push(Widget::new(
                302,
                WidgetKind::Label {
                    text: "Empty directory".into(),
                    font_size: 13.5,
                    color: muted,
                },
            ));
        }
        PaneLoadState::Error(msg) => {
            rows.push(Widget::new(
                303,
                WidgetKind::Label {
                    text: format!("Unable to read directory: {msg}"),
                    font_size: 13.5,
                    color: error_col,
                },
            ));
        }
        PaneLoadState::Ready => {
            for (idx, entry) in active_tab.entries.iter().take(64).enumerate() {
                let kind_tag = if entry.is_dir { "[DIR]" } else { "     " };
                let git_tag = active_tab
                    .git_summary
                    .as_ref()
                    .and_then(|g| g.badge_for(&entry.path))
                    .map(|b| format!("[{}] ", b.short_label()))
                    .unwrap_or_default();
                let sel = if active_tab.selected.contains(&entry.path) {
                    "✓ "
                } else {
                    "  "
                };
                let size_str = if entry.is_dir {
                    "—".into()
                } else {
                    format_human_size(entry.size_bytes)
                };
                let mode_str = format_unix_mode(entry.unix_mode);
                rows.push(Widget::new(
                    400 + idx as u64,
                    WidgetKind::Label {
                        text: format!(
                            "{sel}{kind_tag} {git_tag}{}   {size_str}   {mode_str}",
                            entry.name
                        ),
                        font_size: 13.0,
                        color: on_surface,
                    },
                ));
            }
        }
    }

    let list_pane = Widget::new(300, WidgetKind::ScrollView { scroll_offset_y: 0.0 })
        .with_style(LayoutStyle {
            direction: Direction::Column,
            gap: 4.0,
            flex_grow: 1.0,
            ..Default::default()
        })
        .with_children(rows);

    let mut body_panes = vec![sidebar, list_pane];

    // 5. Optional Preview Inspector pane
    if let Some(prev) = preview {
        body_panes.push(build_preview_pane(prev, theme));
    }

    let status_text = format!(
        "{} items · {} selected · {}",
        active_tab.entries.len(),
        active_tab.selected.len(),
        active_tab.cwd.display()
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
        padding: Edges::all(12.0),
        gap: 8.0,
        ..Default::default()
    })
    .with_children(vec![
        Widget::new(
            10,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: Some(ColorRGBA::TRANSPARENT),
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            gap: 6.0,
            ..Default::default()
        })
        .with_children(tab_widgets),
        Widget::new(
            11,
            WidgetKind::GlassPanel {
                radii: CornerRadii::uniform(10.0),
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::symmetric(8.0, 4.0),
            gap: 4.0,
            ..Default::default()
        })
        .with_children(crumb_widgets),
        Widget::new(
            12,
            WidgetKind::GlassPanel {
                radii: CornerRadii::ZERO,
                tint_override: Some(ColorRGBA::TRANSPARENT),
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            gap: 10.0,
            flex_grow: 1.0,
            ..Default::default()
        })
        .with_children(body_panes),
        Widget::new(
            13,
            WidgetKind::Label {
                text: status_text,
                font_size: 11.5,
                color: muted,
            },
        ),
    ])
}

fn build_preview_pane(preview: &FilePreview, theme: &ThemeTokens) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 0.8);
    let summary_lines: Vec<String> = match preview {
        FilePreview::Loading => vec!["Loading preview…".into()],
        FilePreview::Empty => vec!["Empty file (0 B)".into()],
        FilePreview::DirectorySummary {
            item_count,
            dir_count,
            file_count,
        } => vec![
            "Directory".into(),
            format!("{item_count} items ({dir_count} dirs, {file_count} files)"),
        ],
        FilePreview::HighlightedCode {
            language,
            lines,
            truncated,
        } => {
            let mut v = vec![format!(
                "Code ({language}){}",
                if *truncated { " · truncated" } else { "" }
            )];
            for line in lines.iter().take(24) {
                let plain: String = line.iter().map(|s| s.text.as_str()).collect();
                v.push(plain);
            }
            v
        }
        FilePreview::PlainText(txt) => {
            let mut v = vec![format!("Text ({}, {} B)", txt.line_ending, txt.total_bytes_read)];
            v.extend(txt.lines.iter().take(24).cloned());
            v
        }
        FilePreview::Image(meta) => vec![
            format!("{} Image", meta.format),
            format!("{} × {} px ({:.2} MP)", meta.width, meta.height, meta.megapixels()),
            format!("Color: {}", meta.color_mode),
            format!("Size: {}", format_human_size(meta.file_size_bytes)),
        ],
        FilePreview::Archive(arch) => {
            let mut v = vec![
                format!("{:?} Archive ({} entries)", arch.format, arch.entries.len()),
                format!("Uncompressed: {}", format_human_size(arch.total_uncompressed)),
            ];
            if arch.unsafe_entry_count > 0 {
                v.push(format!(
                    "WARNING: {} Zip-Slip unsafe paths detected!",
                    arch.unsafe_entry_count
                ));
            }
            for e in arch.entries.iter().take(12) {
                v.push(e.path.clone());
            }
            v
        }
        FilePreview::Hex(hex) => {
            let mut v = vec![format!("{} ({} B)", hex.magic_label, hex.total_bytes)];
            v.extend(hex.rows.iter().take(16).cloned());
            v
        }
        FilePreview::Error(e) => vec![format!("Preview error: {e}")],
    };

    let children = summary_lines
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            Widget::new(
                800 + i as u64,
                WidgetKind::Label {
                    text: line,
                    font_size: if i == 0 { 13.0 } else { 11.5 },
                    color: if i == 0 { on_surface } else { muted },
                },
            )
        })
        .collect();

    Widget::new(
        799,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(10.0),
        gap: 4.0,
        width: Some(320.0),
        ..Default::default()
    })
    .with_children(children)
}
