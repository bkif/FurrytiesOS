//! `36px` floating Liquid Glass Top Bar with workspace pills, active window title,
//! live CPU/RAM/GPU sparklines, network/audio indicators, and clock.

use chrono::Local;
use onyx_ipc::types::{SystemStatus, ThemeTokens};
use onyx_ui::layout::{AlignItems, Direction, Edges, JustifyContent, LayoutStyle};
use onyx_ui::math::{ColorRGBA, CornerRadii};
use onyx_ui::widget::{Widget, WidgetKind};
use std::collections::VecDeque;

pub const TOPBAR_HEIGHT_PX: f32 = 36.0;

/// Maintains short sparkline histories and builds the Top Bar widget tree.
pub struct TopBar {
    cpu_history: VecDeque<f32>,
    ram_history: VecDeque<f32>,
    gpu_history: VecDeque<f32>,
}

impl TopBar {
    pub fn new() -> Self {
        Self {
            cpu_history: VecDeque::with_capacity(48),
            ram_history: VecDeque::with_capacity(48),
            gpu_history: VecDeque::with_capacity(48),
        }
    }

    pub fn push_metrics(&mut self, status: &SystemStatus) {
        push_bounded(&mut self.cpu_history, status.metrics.cpu.total_usage_percent / 100.0);
        push_bounded(&mut self.ram_history, status.metrics.memory.usage_percent() / 100.0);
        push_bounded(&mut self.gpu_history, status.metrics.gpu.utilization_percent / 100.0);
    }

    pub fn build_tree(&self, status: &SystemStatus, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
        let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

        let mut ws_pills = Vec::new();
        for ws in &status.workspaces {
            ws_pills.push(Widget::new(
                100 + ws.id as u64,
                WidgetKind::Button {
                    label: ws.name.clone(),
                    action_id: format!("ws:{}", ws.id),
                    radii: CornerRadii::PILL,
                },
            ));
        }

        let active_title = status
            .workspaces
            .iter()
            .flat_map(|w| w.windows.iter())
            .find(|win| win.focused)
            .map(|win| win.title.clone())
            .unwrap_or_else(|| "Onyx OS Desktop".into());

        let clock = Local::now().format("%a %d %b  %H:%M").to_string();

        Widget::new(
            1,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::symmetric(14.0, 4.0),
            gap: 12.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            height: Some(TOPBAR_HEIGHT_PX),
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
                gap: 4.0,
                ..Default::default()
            })
            .with_children(ws_pills),
            Widget::new(
                20,
                WidgetKind::Label {
                    text: active_title,
                    font_size: 13.0,
                    color: on_surface,
                },
            ),
            Widget::new(
                30,
                WidgetKind::Sparkline {
                    samples: self.cpu_history.iter().copied().collect(),
                    color: primary,
                },
            ),
            Widget::new(
                31,
                WidgetKind::Sparkline {
                    samples: self.gpu_history.iter().copied().collect(),
                    color: tertiary,
                },
            ),
            Widget::new(
                40,
                WidgetKind::Label {
                    text: clock,
                    font_size: 13.0,
                    color: on_surface,
                },
            ),
        ])
    }
}

impl Default for TopBar {
    fn default() -> Self {
        Self::new()
    }
}

fn push_bounded(buf: &mut VecDeque<f32>, val: f32) {
    if buf.len() >= 48 {
        buf.pop_front();
    }
    buf.push_back(val.clamp(0.0, 1.0));
}
