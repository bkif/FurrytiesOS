//! `36px` floating Liquid Glass Top Bar orchestrating workspaces, active window
//! breadcrumbs, MPRIS2 media capsule, hardware telemetry sparklines, SNI system
//! tray, and clock/calendar.

pub mod clock;
pub mod media;
pub mod telemetry;
pub mod tray;
pub mod workspaces;

use crate::topbar::clock::ClockModule;
use crate::topbar::media::MediaCapsule;
use crate::topbar::telemetry::TopBarTelemetry;
use crate::topbar::tray::SystemTray;
use crate::topbar::workspaces::WorkspaceStrip;
use furryties_ipc::types::{SystemStatus, ThemeTokens};
use furryties_ui::layout::{AlignItems, Direction, Edges, JustifyContent, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub const TOPBAR_HEIGHT_PX: f32 = 36.0;

/// Full Top Bar state aggregating all status bar modules.
#[derive(Debug)]
pub struct TopBar {
    pub workspaces: WorkspaceStrip,
    pub telemetry: TopBarTelemetry,
    pub tray: SystemTray,
    pub clock: ClockModule,
    pub media: MediaCapsule,
    pub unread_notifications: usize,
    pub dnd_active: bool,
}

impl TopBar {
    pub fn new() -> Self {
        Self {
            workspaces: WorkspaceStrip::new(),
            telemetry: TopBarTelemetry::new(),
            tray: SystemTray::new(),
            clock: ClockModule::new(),
            media: MediaCapsule::new(),
            unread_notifications: 0,
            dnd_active: false,
        }
    }

    pub fn push_metrics(&mut self, status: &SystemStatus) {
        self.telemetry.push_status(status);
        self.workspaces.sync(&status.workspaces);
    }

    pub fn step(&mut self, dt: f32) {
        self.workspaces.step(dt);
        self.media.step(dt);
        self.clock.pomodoro.tick(dt);
    }

    pub fn active_window_title(status: &SystemStatus) -> String {
        status
            .workspaces
            .iter()
            .flat_map(|w| w.windows.iter())
            .find(|win| win.focused)
            .map(|win| format!("{} — {}", win.app_id, win.title))
            .unwrap_or_else(|| "FurrytiesOS Desktop".into())
    }

    pub fn build_tree(&self, status: &SystemStatus, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let mut children = vec![
            self.workspaces.build_widget(theme),
            Widget::new(
                20,
                WidgetKind::Label {
                    text: Self::active_window_title(status),
                    font_size: 13.0,
                    color: on_surface,
                },
            ),
        ];

        if let Some(media_widget) = self.media.build_widget(theme) {
            children.push(media_widget);
        }

        children.push(self.telemetry.build_widget(theme));
        children.push(self.tray.build_widget(theme));

        let cc_badge = if self.dnd_active {
            "DND".into()
        } else if self.unread_notifications > 0 {
            format!("CC({})", self.unread_notifications)
        } else {
            format!("{}%", (status.audio.sink_volume * 100.0).round() as u32)
        };
        children.push(Widget::new(
            35,
            WidgetKind::Button {
                label: cc_badge,
                action_id: "shell:toggle_control_center".into(),
                radii: CornerRadii::PILL,
            },
        ));
        children.push(self.clock.build_widget(theme));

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
            gap: 10.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            height: Some(TOPBAR_HEIGHT_PX),
            ..Default::default()
        })
        .with_children(children)
    }
}

impl Default for TopBar {
    fn default() -> Self {
        Self::new()
    }
}
