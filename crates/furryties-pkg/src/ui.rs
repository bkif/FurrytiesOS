//! Liquid Glass `furryties-ui` package store, update manager, PKGBUILD auditor,
//! and Btrfs snapshot rollback view for `furryties-pkg`.

use crate::alpm::format_bytes;
use crate::aur::AuditSeverity;
use crate::transaction::PackageManager;
use furryties_ipc::app_types::{PackageQuery, ServiceState};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PkgTab {
    #[default]
    Installed,
    Updates,
    ExploreAur,
    Orphans,
    Snapshots,
}

impl PkgTab {
    pub fn all() -> &'static [Self] {
        &[
            Self::Installed,
            Self::Updates,
            Self::ExploreAur,
            Self::Orphans,
            Self::Snapshots,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Installed => "Installed",
            Self::Updates => "Updates",
            Self::ExploreAur => "Explore / AUR",
            Self::Orphans => "Orphans",
            Self::Snapshots => "Btrfs Snapshots",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PkgUiState {
    pub active_tab: PkgTab,
    pub search_query: String,
    pub auto_snapshot: bool,
}

/// Builds the complete Liquid Glass `furryties-pkg` UI widget tree.
pub fn build_pkg_ui(mgr: &PackageManager, ui_state: &PkgUiState, theme: &ThemeTokens) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);

    let updates = mgr.updates();
    let orphans = mgr.orphans();

    let mut tab_buttons = Vec::new();
    for (idx, &tab) in PkgTab::all().iter().enumerate() {
        let suffix = match tab {
            PkgTab::Updates if !updates.is_empty() => format!(" ({})", updates.len()),
            PkgTab::Orphans if !orphans.is_empty() => format!(" ({})", orphans.len()),
            _ => String::new(),
        };
        let prefix = if tab == ui_state.active_tab { "• " } else { "" };
        tab_buttons.push(Widget::new(
            20 + idx as u64,
            WidgetKind::Button {
                label: format!("{prefix}{}{suffix}", tab.label()),
                action_id: format!("pkg.tab.{idx}"),
                radii: CornerRadii::PILL,
            },
        ));
    }

    let mut root_children = vec![
        Widget::new(
            10,
            WidgetKind::Label {
                text: format!(
                    "Furryties Package Manager  •  Installed: {}  •  Updates: {}  •  Snapshots: {}",
                    mgr.db.local.len(),
                    updates.len(),
                    mgr.snapshots.records.len()
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            15,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(6.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(tab_buttons),
        Widget::new(
            30,
            WidgetKind::TextInput {
                value: ui_state.search_query.clone(),
                placeholder: "Search official Arch repos, Furryties repo, or AUR...".into(),
                cursor: ui_state.search_query.len(),
                password: false,
            },
        ),
    ];

    match &mgr.state {
        ServiceState::Loading => {
            root_children.push(Widget::new(
                40,
                WidgetKind::Label {
                    text: "Loading /var/lib/pacman local and sync databases...".into(),
                    font_size: 13.0,
                    color: primary,
                },
            ));
        }
        ServiceState::Empty => {
            root_children.push(Widget::new(
                41,
                WidgetKind::Label {
                    text: "No packages indexed yet.".into(),
                    font_size: 13.0,
                    color: muted,
                },
            ));
        }
        ServiceState::Error(msg) => {
            root_children.push(Widget::new(
                42,
                WidgetKind::Label {
                    text: format!("ALPM Error: {msg}"),
                    font_size: 13.0,
                    color: error,
                },
            ));
        }
        ServiceState::HardwareFallback { reason, .. } => {
            root_children.push(Widget::new(
                43,
                WidgetKind::Label {
                    text: format!("Fallback Mode: {reason}"),
                    font_size: 12.5,
                    color: tertiary,
                },
            ));
        }
        ServiceState::Ready(()) => {}
    }

    let mut body_children = Vec::new();
    match ui_state.active_tab {
        PkgTab::Installed | PkgTab::ExploreAur => {
            let query = PackageQuery {
                pattern: ui_state.search_query.clone(),
                installed_only: ui_state.active_tab == PkgTab::Installed,
                updates_only: false,
                orphans_only: false,
                include_aur: ui_state.active_tab == PkgTab::ExploreAur,
                limit: 20,
            };
            let results = mgr.query(&query);
            if results.is_empty() {
                body_children.push(Widget::new(
                    200,
                    WidgetKind::Label {
                        text: "No matching packages found.".into(),
                        font_size: 12.5,
                        color: muted,
                    },
                ));
            } else {
                for (i, pkg) in results.iter().enumerate() {
                    let update_badge = pkg
                        .available_version
                        .as_deref()
                        .map(|v| format!(" -> {v}"))
                        .unwrap_or_default();
                    body_children.push(Widget::new(
                        210 + i as u64,
                        WidgetKind::Label {
                            text: format!(
                                "{:24} {:18}{}  [{:?}]  {}  —  {}",
                                pkg.name,
                                pkg.version,
                                update_badge,
                                pkg.source,
                                format_bytes(pkg.installed_size_bytes),
                                pkg.description
                            ),
                            font_size: 12.0,
                            color: if pkg.installed { on_surface } else { muted },
                        },
                    ));
                }
            }
        }
        PkgTab::Updates => {
            if updates.is_empty() {
                body_children.push(Widget::new(
                    300,
                    WidgetKind::Label {
                        text: "System is fully up to date.".into(),
                        font_size: 13.0,
                        color: primary,
                    },
                ));
            } else {
                for (i, u) in updates.iter().take(20).enumerate() {
                    body_children.push(Widget::new(
                        310 + i as u64,
                        WidgetKind::Label {
                            text: format!(
                                "{:24} {} -> {}  [{}]  DL {}",
                                u.name,
                                u.old_version,
                                u.new_version,
                                u.repo,
                                format_bytes(u.download_bytes)
                            ),
                            font_size: 12.0,
                            color: on_surface,
                        },
                    ));
                }
            }
        }
        PkgTab::Orphans => {
            if orphans.is_empty() {
                body_children.push(Widget::new(
                    400,
                    WidgetKind::Label {
                        text: "No orphaned dependency packages detected.".into(),
                        font_size: 13.0,
                        color: muted,
                    },
                ));
            } else {
                for (i, o) in orphans.iter().take(20).enumerate() {
                    body_children.push(Widget::new(
                        410 + i as u64,
                        WidgetKind::Label {
                            text: format!(
                                "{:24} {:16}  {}",
                                o.name,
                                o.version,
                                format_bytes(o.installed_size)
                            ),
                            font_size: 12.0,
                            color: tertiary,
                        },
                    ));
                }
            }
        }
        PkgTab::Snapshots => {
            if mgr.snapshots.records.is_empty() {
                body_children.push(Widget::new(
                    500,
                    WidgetKind::Label {
                        text: "No pre-upgrade Btrfs snapshots recorded yet.".into(),
                        font_size: 12.5,
                        color: muted,
                    },
                ));
            } else {
                for (i, snap) in mgr.snapshots.records.iter().take(15).enumerate() {
                    body_children.push(Widget::new(
                        510 + i as u64,
                        WidgetKind::Label {
                            text: format!(
                                "{}  •  {}  •  {} pkg(s)  {}",
                                snap.name,
                                snap.reason,
                                snap.packages_affected.len(),
                                if snap.pinned { "[PINNED]" } else { "" }
                            ),
                            font_size: 12.0,
                            color: on_surface,
                        },
                    ));
                }
            }
        }
    }

    // PKGBUILD Security Audit summary card when present
    if let Some(ref audit) = mgr.last_audit {
        let audit_color = if audit.safe_to_auto_build {
            primary
        } else {
            error
        };
        body_children.push(Widget::new(
            600,
            WidgetKind::Label {
                text: format!(
                    "PKGBUILD Audit ({}) — Risk Score: {}/100  •  Findings: {}  •  Auto-Build: {}",
                    audit.pkgname.as_deref().unwrap_or("unknown"),
                    audit.risk_score,
                    audit.findings.len(),
                    if audit.safe_to_auto_build { "ALLOWED" } else { "BLOCKED" }
                ),
                font_size: 12.5,
                color: audit_color,
            },
        ));
        for (i, f) in audit.findings.iter().take(5).enumerate() {
            let col = if f.severity >= AuditSeverity::High {
                error
            } else {
                tertiary
            };
            body_children.push(Widget::new(
                610 + i as u64,
                WidgetKind::Label {
                    text: format!(
                        "  [{}] L{} {} — {}",
                        f.severity.label(),
                        f.line,
                        f.rule_id,
                        f.rationale
                    ),
                    font_size: 11.5,
                    color: col,
                },
            ));
        }
    }

    // Active Transaction Plan Preview card
    if let Some(ref plan) = mgr.last_plan {
        body_children.push(Widget::new(
            700,
            WidgetKind::Label {
                text: format!(
                    "Dry-Run Plan: {}  •  Snapshot: {}  •  Download: {}",
                    plan.summary.message,
                    plan.summary.snapshot_name.as_deref().unwrap_or("none"),
                    format_bytes(plan.summary.download_bytes)
                ),
                font_size: 12.0,
                color: primary,
            },
        ));
    }

    root_children.push(
        Widget::new(
            100,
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
        .with_children(body_children),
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
