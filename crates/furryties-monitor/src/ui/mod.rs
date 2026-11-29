//! Liquid Glass `furryties-ui` dashboard views for `furryties-monitor`.
//!
//! Renders explicit `Loading`, `Empty`, `Error`, and `HardwareFallback` states
//! across Overview, GPU, Processes, Storage/Network, and Alerts tabs.

pub mod gpu_view;
pub mod overview;
pub mod process_view;
pub mod storage_net;

use crate::alerts::{AlertEngine, AlertSeverity};
use crate::history::{TelemetryHistory, TimeResolution};
use crate::processes::{ProcessEntry, ProcessFilter, ProcessTree};
use crate::sensors::NetInterfaceRate;
use furryties_ipc::app_types::ServiceState;
use furryties_ipc::types::{PerformanceProfile, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Primary navigation tabs inside `furryties-monitor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MonitorTab {
    #[default]
    Overview,
    Gpu,
    Processes,
    StorageNet,
    Alerts,
}

impl MonitorTab {
    pub fn all() -> &'static [Self] {
        &[
            Self::Overview,
            Self::Gpu,
            Self::Processes,
            Self::StorageNet,
            Self::Alerts,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Gpu => "GPU & Compute",
            Self::Processes => "Processes",
            Self::StorageNet => "Storage & Net",
            Self::Alerts => "Alerts",
        }
    }
}

impl std::str::FromStr for MonitorTab {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "overview" | "cpu" | "system" => Ok(Self::Overview),
            "gpu" | "compute" => Ok(Self::Gpu),
            "processes" | "procs" | "ps" => Ok(Self::Processes),
            "storage" | "net" | "storage-net" | "io" => Ok(Self::StorageNet),
            "alerts" | "rules" => Ok(Self::Alerts),
            other => Err(format!("unknown monitor tab '{other}'")),
        }
    }
}

/// Interactive UI state driving the `furryties-monitor` Liquid Glass dashboard.
#[derive(Debug, Clone)]
pub struct MonitorUiState {
    pub active_tab: MonitorTab,
    pub resolution: TimeResolution,
    pub tree_mode: bool,
    pub selected_pid: Option<i32>,
    pub collapsed_pids: BTreeSet<i32>,
    pub process_filter: ProcessFilter,
    pub active_profile: PerformanceProfile,
    pub telemetry_state: ServiceState<()>,
    pub last_status_banner: Option<String>,
}

impl Default for MonitorUiState {
    fn default() -> Self {
        Self {
            active_tab: MonitorTab::Overview,
            resolution: TimeResolution::OneSec,
            tree_mode: false,
            selected_pid: None,
            collapsed_pids: BTreeSet::new(),
            process_filter: ProcessFilter::default(),
            active_profile: PerformanceProfile::DevAi,
            telemetry_state: ServiceState::Loading,
            last_status_banner: None,
        }
    }
}

/// Builds the complete `furryties-monitor` dashboard widget tree for the active tab and state.
pub fn build_dashboard(
    state: &MonitorUiState,
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    tree: &ProcessTree,
    interfaces: &[NetInterfaceRate],
    alerts: &AlertEngine,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let on_surface_variant = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let active_alerts = alerts.active_alerts();
    let crit_count = active_alerts
        .iter()
        .filter(|a| a.severity == AlertSeverity::Critical)
        .count();

    let mut header_children = vec![
        Widget::new(
            10,
            WidgetKind::Label {
                text: format!(
                    "Furryties System Monitor  •  Profile: {}  •  Window: {}",
                    state.active_profile,
                    state.resolution.label()
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
    ];

    let mut tab_buttons = Vec::new();
    for (idx, tab) in MonitorTab::all().iter().enumerate() {
        let label = if *tab == MonitorTab::Alerts && !active_alerts.is_empty() {
            format!(
                "{}{} ({})",
                if *tab == state.active_tab { "• " } else { "" },
                tab.label(),
                active_alerts.len()
            )
        } else if *tab == state.active_tab {
            format!("• {}", tab.label())
        } else {
            tab.label().to_string()
        };
        tab_buttons.push(Widget::new(
            20 + idx as u64,
            WidgetKind::Button {
                label,
                action_id: format!("monitor.tab.{}", idx),
                radii: CornerRadii::PILL,
            },
        ));
    }

    header_children.push(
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
    );

    let mut root_children = vec![
        Widget::new(
            2,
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
        .with_children(header_children),
    ];

    // Explicit ServiceState banner (Loading / Empty / Error / HardwareFallback).
    match &state.telemetry_state {
        ServiceState::Loading => {
            root_children.push(build_state_card(
                50,
                "Loading telemetry stream...",
                "Connecting to furrytiesd IPC bus and warming hardware counters.",
                primary,
                on_surface_variant,
            ));
        }
        ServiceState::Empty => {
            root_children.push(build_state_card(
                51,
                "No telemetry samples yet",
                "Waiting for the first hardware tick from furrytiesd or local /proc sensors.",
                on_surface_variant,
                on_surface_variant,
            ));
        }
        ServiceState::Error(msg) => {
            root_children.push(build_state_card(
                52,
                "Telemetry Link Error",
                msg,
                error,
                on_surface,
            ));
        }
        ServiceState::HardwareFallback { reason, .. } => {
            root_children.push(build_state_card(
                53,
                "Hardware Fallback Active",
                reason,
                tertiary,
                on_surface_variant,
            ));
        }
        ServiceState::Ready(()) => {}
    }

    if !active_alerts.is_empty() {
        let banner_color = if crit_count > 0 { error } else { tertiary };
        root_children.push(build_state_card(
            60,
            &format!(
                "{} Active Alert{} ({} Critical)",
                active_alerts.len(),
                if active_alerts.len() == 1 { "" } else { "s" },
                crit_count
            ),
            &active_alerts[0].message,
            banner_color,
            on_surface,
        ));
    }

    let body = match state.active_tab {
        MonitorTab::Overview => overview::build_overview_panel(history, state.resolution, theme),
        MonitorTab::Gpu => gpu_view::build_gpu_panel(history, state.resolution, theme),
        MonitorTab::Processes => process_view::build_process_panel(state, procs, tree, theme),
        MonitorTab::StorageNet => {
            storage_net::build_storage_net_panel(history, interfaces, state.resolution, theme)
        }
        MonitorTab::Alerts => build_alerts_panel(alerts, theme),
    };
    root_children.push(body);

    if let Some(ref status) = state.last_status_banner {
        root_children.push(Widget::new(
            990,
            WidgetKind::Label {
                text: status.clone(),
                font_size: 12.0,
                color: on_surface_variant,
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
        padding: Edges::all(16.0),
        gap: 10.0,
        ..Default::default()
    })
    .with_children(root_children)
}

/// Legacy single-screen builder preserving compatibility with callers expecting the original signature.
pub fn build_monitor_ui(
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    theme: &ThemeTokens,
) -> Widget {
    let mut state = MonitorUiState::default();
    state.telemetry_state = if history.sample_count() == 0 {
        ServiceState::Empty
    } else {
        ServiceState::Ready(())
    };
    let tree = ProcessTree::build(procs);
    let alerts = AlertEngine::with_default_rules();
    build_dashboard(&state, history, procs, &tree, &[], &alerts, theme)
}

pub(crate) fn build_state_card(
    id: u64,
    title: &str,
    detail: &str,
    title_color: ColorRGBA,
    detail_color: ColorRGBA,
) -> Widget {
    Widget::new(
        id,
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
            id + 1,
            WidgetKind::Label {
                text: title.to_string(),
                font_size: 13.5,
                color: title_color,
            },
        ),
        Widget::new(
            id + 2,
            WidgetKind::Label {
                text: detail.to_string(),
                font_size: 12.0,
                color: detail_color,
            },
        ),
    ])
}

fn build_alerts_panel(alerts: &AlertEngine, theme: &ThemeTokens) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let mut children = vec![Widget::new(
        5000,
        WidgetKind::Label {
            text: format!(
                "Alert Rules ({})  •  Active: {}  •  History: {}",
                alerts.rules().len(),
                alerts.active_alerts().len(),
                alerts.history().len()
            ),
            font_size: 14.5,
            color: on_surface,
        },
    )];

    let active = alerts.active_alerts();
    if active.is_empty() {
        children.push(Widget::new(
            5005,
            WidgetKind::Label {
                text: "All hardware and process thresholds within nominal operating range.".into(),
                font_size: 12.5,
                color: muted,
            },
        ));
    } else {
        for (idx, ev) in active.iter().take(10).enumerate() {
            let color = match ev.severity {
                AlertSeverity::Critical => error,
                AlertSeverity::Warning => tertiary,
                AlertSeverity::Info => on_surface,
            };
            children.push(Widget::new(
                5010 + idx as u64,
                WidgetKind::Label {
                    text: format!(
                        "[{}] {} — {} ({:?})",
                        ev.severity.label(),
                        ev.rule_id,
                        ev.message,
                        ev.state
                    ),
                    font_size: 12.5,
                    color,
                },
            ));
        }
    }

    for (idx, rule) in alerts.rules().iter().enumerate() {
        children.push(Widget::new(
            5100 + idx as u64,
            WidgetKind::Label {
                text: format!(
                    "Rule {:22}  {:16}  thr={:>5.1}{}  hyst={:.1}  sustain={}t  enabled={}  muted={}",
                    rule.id,
                    rule.metric.label(),
                    rule.threshold,
                    rule.metric.unit(),
                    rule.hysteresis,
                    rule.sustain_ticks,
                    rule.enabled,
                    rule.muted
                ),
                font_size: 11.5,
                color: muted,
            },
        ));
    }

    Widget::new(
        500,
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
