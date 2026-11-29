//! Dynamic 1..9 workspace pill strip with occupancy counts, urgent alerts,
//! layout mode badge, hover preview tooltips, and spring indicator motion.

use furryties_ipc::types::{ThemeTokens, WorkspaceSnapshot};
use furryties_ui::layout::{AlignItems, Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};

/// Visual state for a single workspace pill in the Top Bar.
#[derive(Debug, Clone)]
pub struct WorkspacePillState {
    pub id: u8,
    pub name: String,
    pub active: bool,
    pub window_count: usize,
    pub urgent: bool,
    pub layout: String,
    pub width_spring: Spring1D,
    pub urgent_pulse: f32,
}

impl WorkspacePillState {
    pub fn new(id: u8) -> Self {
        Self {
            id,
            name: id.to_string(),
            active: id == 1,
            window_count: 0,
            urgent: false,
            layout: "bsp".into(),
            width_spring: Spring1D::new(if id == 1 { 36.0 } else { 24.0 }, SpringConfig::SNAPPY),
            urgent_pulse: 0.0,
        }
    }
}

/// Manages the workspace strip, hover previews, and spring animations.
#[derive(Debug)]
pub struct WorkspaceStrip {
    pub pills: Vec<WorkspacePillState>,
    pub hovered_workspace: Option<u8>,
    pub show_empty_workspaces: bool,
    pub active_layout_label: String,
}

impl WorkspaceStrip {
    pub fn new() -> Self {
        Self {
            pills: (1..=9).map(WorkspacePillState::new).collect(),
            hovered_workspace: None,
            show_empty_workspaces: false,
            active_layout_label: "BSP".into(),
        }
    }

    /// Synchronizes workspace pills from a fresh compositor snapshot.
    pub fn sync(&mut self, snapshots: &[WorkspaceSnapshot]) {
        for snap in snapshots {
            if let Some(pill) = self.pills.iter_mut().find(|p| p.id == snap.id) {
                pill.name = snap.name.clone();
                pill.active = snap.active;
                pill.window_count = snap.windows.len();
                pill.layout = snap.layout.clone();
                if snap.active {
                    pill.urgent = false;
                    self.active_layout_label = match snap.layout.as_str() {
                        "master-stack" => "MST".into(),
                        "monocle" => "MON".into(),
                        "floating" => "FLT".into(),
                        _ => "BSP".into(),
                    };
                }
                let target_w = if pill.active {
                    38.0
                } else if pill.window_count > 0 {
                    28.0
                } else {
                    22.0
                };
                pill.width_spring.set_target(target_w);
            }
        }
    }

    pub fn mark_urgent(&mut self, workspace_id: u8) {
        if let Some(pill) = self.pills.iter_mut().find(|p| p.id == workspace_id) {
            if !pill.active {
                pill.urgent = true;
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        for pill in &mut self.pills {
            pill.width_spring.step(dt);
            if pill.urgent {
                pill.urgent_pulse = (pill.urgent_pulse + dt * 4.5) % std::f32::consts::TAU;
            } else {
                pill.urgent_pulse = 0.0;
            }
        }
    }

    /// Returns visible workspace pills (active, occupied, urgent, or first 5).
    pub fn visible_pills(&self) -> Vec<&WorkspacePillState> {
        self.pills
            .iter()
            .filter(|p| {
                self.show_empty_workspaces
                    || p.active
                    || p.window_count > 0
                    || p.urgent
                    || p.id <= 5
            })
            .collect()
    }

    /// Builds the hover preview summary for a workspace from compositor snapshots.
    pub fn hover_preview(&self, snapshots: &[WorkspaceSnapshot]) -> Option<Vec<String>> {
        let hovered = self.hovered_workspace?;
        let ws = snapshots.iter().find(|w| w.id == hovered)?;
        if ws.windows.is_empty() {
            return Some(vec![format!("Workspace {} (empty)", ws.id)]);
        }
        Some(
            ws.windows
                .iter()
                .map(|w| format!("{} — {}", w.app_id, w.title))
                .collect(),
        )
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let mut children = Vec::new();
        for pill in self.visible_pills() {
            let label = if pill.active {
                format!("{}·{}", pill.name, pill.window_count)
            } else if pill.urgent {
                format!("{}!", pill.name)
            } else {
                pill.name.clone()
            };
            children.push(
                Widget::new(
                    100 + pill.id as u64,
                    WidgetKind::Button {
                        label,
                        action_id: format!("ws:{}", pill.id),
                        radii: CornerRadii::PILL,
                    },
                )
                .with_style(LayoutStyle {
                    width: Some(pill.width_spring.value.max(22.0)),
                    height: Some(24.0),
                    ..Default::default()
                }),
            );
        }
        children.push(Widget::new(
            120,
            WidgetKind::Label {
                text: self.active_layout_label.clone(),
                font_size: 11.0,
                color: on_surface.with_alpha(0.75),
            },
        ));

        Widget::new(
            10,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: Some(ColorRGBA::TRANSPARENT),
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::symmetric(4.0, 0.0),
            gap: 4.0,
            align_items: AlignItems::Center,
            ..Default::default()
        })
        .with_children(children)
    }
}

impl Default for WorkspaceStrip {
    fn default() -> Self {
        Self::new()
    }
}
