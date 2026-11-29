//! Persistent notification history drawer with per-application grouping,
//! urgency filtering, unread tracking, and bulk clear actions.

use furryties_ipc::types::{NotificationPayload, NotificationUrgency, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use std::collections::{BTreeMap, VecDeque};
use uuid::Uuid;

/// Grouped collection of notifications belonging to a single application.
#[derive(Debug, Clone)]
pub struct AppNotificationGroup {
    pub app_name: String,
    pub items: Vec<NotificationPayload>,
}

/// Persistent notification drawer state.
#[derive(Debug)]
pub struct NotificationDrawer {
    pub open: bool,
    pub history: VecDeque<NotificationPayload>,
    pub max_history: usize,
    pub unread_count: usize,
    pub filter_urgency: Option<NotificationUrgency>,
    pub filter_app: Option<String>,
    pub group_by_app: bool,
}

impl NotificationDrawer {
    pub fn new(max_history: usize) -> Self {
        Self {
            open: false,
            history: VecDeque::with_capacity(max_history),
            max_history: max_history.max(16),
            unread_count: 0,
            filter_urgency: None,
            filter_app: None,
            group_by_app: true,
        }
    }

    pub fn record(&mut self, payload: NotificationPayload) {
        if self.history.len() >= self.max_history {
            self.history.pop_back();
        }
        self.history.push_front(payload);
        if !self.open {
            self.unread_count = self.unread_count.saturating_add(1);
        }
    }

    pub fn open(&mut self) {
        self.open = true;
        self.unread_count = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn remove(&mut self, id: Uuid) -> bool {
        let before = self.history.len();
        self.history.retain(|n| n.id != id);
        self.history.len() != before
    }

    pub fn clear_app(&mut self, app_name: &str) {
        self.history.retain(|n| n.app_name != app_name);
    }

    pub fn clear_all(&mut self) {
        self.history.clear();
        self.unread_count = 0;
    }

    pub fn filtered(&self) -> Vec<&NotificationPayload> {
        self.history
            .iter()
            .filter(|n| {
                self.filter_urgency.map_or(true, |u| n.urgency == u)
                    && self
                        .filter_app
                        .as_deref()
                        .map_or(true, |a| n.app_name.eq_ignore_ascii_case(a))
            })
            .collect()
    }

    pub fn grouped_by_app(&self) -> Vec<AppNotificationGroup> {
        let mut map: BTreeMap<String, Vec<NotificationPayload>> = BTreeMap::new();
        for item in self.filtered() {
            map.entry(item.app_name.clone())
                .or_default()
                .push(item.clone());
        }
        map.into_iter()
            .map(|(app_name, items)| AppNotificationGroup { app_name, items })
            .collect()
    }

    pub fn build_tree(&self, theme: &ThemeTokens) -> Option<Widget> {
        if !self.open {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let items = self.filtered();
        let mut children = vec![
            Widget::new(
                681,
                WidgetKind::Label {
                    text: format!("Notifications ({})", items.len()),
                    font_size: 15.0,
                    color: on_surface,
                },
            ),
            Widget::new(
                682,
                WidgetKind::Button {
                    label: "Clear All".into(),
                    action_id: "notify:clear_all".into(),
                    radii: CornerRadii::PILL,
                },
            ),
        ];

        if items.is_empty() {
            children.push(Widget::new(
                683,
                WidgetKind::Label {
                    text: "All caught up — no notifications".into(),
                    font_size: 12.5,
                    color: on_surface.with_alpha(0.65),
                },
            ));
        } else {
            for (idx, n) in items.iter().take(12).enumerate() {
                children.push(Widget::new(
                    690 + idx as u64,
                    WidgetKind::Button {
                        label: format!("[{}] {} — {}", n.app_name, n.title, n.body),
                        action_id: format!("notify:dismiss:{}", n.id),
                        radii: CornerRadii::uniform(10.0),
                    },
                ));
            }
        }

        Some(
            Widget::new(
                680,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::CARD,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(14.0),
                gap: 8.0,
                width: Some(360.0),
                ..Default::default()
            })
            .with_children(children),
        )
    }
}

impl Default for NotificationDrawer {
    fn default() -> Self {
        Self::new(128)
    }
}
