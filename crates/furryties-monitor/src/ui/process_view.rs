//! Process table & indented hierarchy tree view with search bar, preset filters,
//! grouped top consumers, inspector detail card, and POSIX signal controls.

use crate::processes::filter::{top_consumers_by_name, ProcessViewPreset};
use crate::processes::{ProcessEntry, ProcessSummary, ProcessTree};
use crate::ui::MonitorUiState;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Builds the interactive Processes dashboard panel.
pub fn build_process_panel(
    state: &MonitorUiState,
    procs: &[ProcessEntry],
    tree: &ProcessTree,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let summary = ProcessSummary::from_entries(procs);
    let filtered = state.process_filter.apply(procs);

    let mut children = Vec::new();

    // Summary & Search Toolbar
    children.push(Widget::new(
        3001,
        WidgetKind::Label {
            text: format!(
                "Processes: {} (Showing {})  •  Run: {}  •  Sleep: {}  •  Zombies: {}  •  Threads: {}  •  RSS: {:.2} GiB",
                summary.total,
                filtered.len(),
                summary.running,
                summary.sleeping,
                summary.zombies,
                summary.total_threads,
                summary.total_rss_kib as f64 / (1024.0 * 1024.0)
            ),
            font_size: 13.0,
            color: on_surface,
        },
    ));

    let presets = [
        ProcessViewPreset::All,
        ProcessViewPreset::UserOnly,
        ProcessViewPreset::RunningOnly,
        ProcessViewPreset::HighCpu,
        ProcessViewPreset::HighMemory,
        ProcessViewPreset::Zombies,
    ];
    let mut toolbar_items = vec![Widget::new(
        3005,
        WidgetKind::TextInput {
            value: state.process_filter.query.clone(),
            placeholder: "Filter by PID, name, cmdline, user, or cgroup...".into(),
            cursor: state.process_filter.query.len(),
            password: false,
        },
    )];
    for (idx, preset) in presets.iter().enumerate() {
        let label = if state.process_filter.preset == *preset {
            format!("• {}", preset.label())
        } else {
            preset.label().into()
        };
        toolbar_items.push(Widget::new(
            3010 + idx as u64,
            WidgetKind::Button {
                label,
                action_id: format!("monitor.preset.{idx}"),
                radii: CornerRadii::PILL,
            },
        ));
    }
    toolbar_items.push(Widget::new(
        3020,
        WidgetKind::Button {
            label: if state.tree_mode { "Tree View" } else { "Flat Table" }.into(),
            action_id: "monitor.toggle_tree".into(),
            radii: CornerRadii::PILL,
        },
    ));

    children.push(
        Widget::new(
            3004,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(8.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(toolbar_items),
    );

    // Table Header
    children.push(Widget::new(
        3030,
        WidgetKind::Label {
            text: format!(
                "{:>7}  {:10}  {:3}  {:>6}  {:>9}  {:>9}  {:>4}  Sort: {} {}",
                "PID",
                "USER",
                "ST",
                "CPU%",
                "RSS(MiB)",
                "IO(KiB/s)",
                "THR",
                state.process_filter.sort_by.label(),
                state.process_filter.direction.indicator()
            ),
            font_size: 11.5,
            color: primary,
        },
    ));

    // Process Rows (Tree or Flat)
    if state.tree_mode {
        let rows = tree.flatten(&state.collapsed_pids);
        if rows.is_empty() {
            children.push(Widget::new(
                3099,
                WidgetKind::Label {
                    text: "No processes matched the active filter.".into(),
                    font_size: 12.5,
                    color: muted,
                },
            ));
        } else {
            for (idx, row) in rows.iter().take(24).enumerate() {
                let is_sel = state.selected_pid == Some(row.pid);
                let marker = if row.collapsed { "[+]" } else { "" };
                children.push(Widget::new(
                    3100 + idx as u64,
                    WidgetKind::Label {
                        text: format!(
                            "{:>7}  {:10}  [{}]  {:>5.1}%  {:>8.1}  {}{}{} (sub:{:.1} MiB)",
                            row.pid,
                            truncate(&row.entry.user, 10),
                            row.entry.state,
                            row.entry.cpu_percent,
                            row.entry.rss_kib as f64 / 1024.0,
                            row.prefix,
                            marker,
                            row.entry.name,
                            row.subtree_rss_kib as f64 / 1024.0
                        ),
                        font_size: 12.0,
                        color: if is_sel { primary } else { on_surface },
                    },
                ));
            }
        }
    } else if filtered.is_empty() {
        children.push(Widget::new(
            3099,
            WidgetKind::Label {
                text: "No processes matched the active filter.".into(),
                font_size: 12.5,
                color: muted,
            },
        ));
    } else {
        for (idx, p) in filtered.iter().take(24).enumerate() {
            let is_sel = state.selected_pid == Some(p.pid);
            children.push(Widget::new(
                3100 + idx as u64,
                WidgetKind::Label {
                    text: format!(
                        "{:>7}  {:10}  [{}]  {:>5.1}%  {:>8.1}  {:>8.1}  {:>4}  {}",
                        p.pid,
                        truncate(&p.user, 10),
                        p.state,
                        p.cpu_percent,
                        p.rss_kib as f64 / 1024.0,
                        p.total_io_rate_kib_s(),
                        p.threads,
                        truncate(p.display_command(), 48)
                    ),
                    font_size: 12.0,
                    color: if is_sel { primary } else { on_surface },
                },
            ));
        }
    }

    // Selected Process Inspector + Signal Actions
    if let Some(sel_pid) = state.selected_pid {
        if let Some(p) = procs.iter().find(|e| e.pid == sel_pid) {
            let ancestry = tree
                .ancestry_names(sel_pid)
                .into_iter()
                .map(|(pid, name)| format!("{name}({pid})"))
                .collect::<Vec<_>>()
                .join(" -> ");
            children.push(
                Widget::new(
                    3400,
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
                .with_children(vec![
                    Widget::new(
                        3401,
                        WidgetKind::Label {
                            text: format!(
                                "Inspector: {} (PID {}, PPID {}, User {}, State {}, Nice {})",
                                p.name, p.pid, p.ppid, p.user, p.state_label(), p.nice
                            ),
                            font_size: 13.0,
                            color: primary,
                        },
                    ),
                    Widget::new(
                        3402,
                        WidgetKind::Label {
                            text: format!(
                                "RSS {:.1} MiB  •  PSS {:.1} MiB  •  Swap {:.1} MiB  •  FDs: {}  •  Cgroup: {}",
                                p.rss_kib as f64 / 1024.0,
                                p.pss_kib as f64 / 1024.0,
                                p.swap_kib as f64 / 1024.0,
                                p.fd_count,
                                if p.cgroup.is_empty() { "/" } else { &p.cgroup }
                            ),
                            font_size: 11.5,
                            color: muted,
                        },
                    ),
                    Widget::new(
                        3403,
                        WidgetKind::Label {
                            text: format!("Ancestry: {ancestry}"),
                            font_size: 11.5,
                            color: muted,
                        },
                    ),
                    Widget::new(
                        3404,
                        WidgetKind::GlassPanel {
                            radii: CornerRadii::PILL,
                            tint_override: None,
                        },
                    )
                    .with_style(LayoutStyle {
                        direction: Direction::Row,
                        padding: Edges::all(4.0),
                        gap: 6.0,
                        ..Default::default()
                    })
                    .with_children(vec![
                        Widget::new(
                            3410,
                            WidgetKind::Button {
                                label: "SIGTERM".into(),
                                action_id: "monitor.signal.term".into(),
                                radii: CornerRadii::PILL,
                            },
                        ),
                        Widget::new(
                            3411,
                            WidgetKind::Button {
                                label: "SIGKILL".into(),
                                action_id: "monitor.signal.kill".into(),
                                radii: CornerRadii::PILL,
                            },
                        ),
                        Widget::new(
                            3412,
                            WidgetKind::Button {
                                label: "SIGSTOP".into(),
                                action_id: "monitor.signal.stop".into(),
                                radii: CornerRadii::PILL,
                            },
                        ),
                        Widget::new(
                            3413,
                            WidgetKind::Button {
                                label: "SIGCONT".into(),
                                action_id: "monitor.signal.cont".into(),
                                radii: CornerRadii::PILL,
                            },
                        ),
                    ]),
                ]),
            );
        }
    }

    // Grouped Top Consumers
    let top_groups = top_consumers_by_name(procs, 5);
    if !top_groups.is_empty() {
        let summary_line = top_groups
            .iter()
            .map(|g| {
                format!(
                    "{} x{} ({:.0} MiB)",
                    g.name,
                    g.process_count,
                    g.total_rss_kib as f64 / 1024.0
                )
            })
            .collect::<Vec<_>>()
            .join("  •  ");
        children.push(Widget::new(
            3500,
            WidgetKind::Label {
                text: format!("Top Memory Groups: {summary_line}"),
                font_size: 11.5,
                color: tertiary,
            },
        ));
    }

    Widget::new(
        300,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(12.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(children)
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
