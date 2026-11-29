//! StatusNotifierItem (SNI) / AppIndicator system tray host registry for `furryties-shell`.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{AlignItems, Direction, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// SNI item status per the FreeDesktop StatusNotifierItem specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrayStatus {
    Passive,
    Active,
    NeedsAttention,
}

/// Action entry inside a tray icon's DBusMenu context menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayMenuAction {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub checked: Option<bool>,
}

/// Registered StatusNotifierItem entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub service_id: String,
    pub app_id: String,
    pub title: String,
    pub icon_name: String,
    pub tooltip: String,
    pub status: TrayStatus,
    pub category: String,
    pub menu: Vec<TrayMenuAction>,
    pub badge_count: u32,
}

impl TrayItem {
    pub fn new(service_id: impl Into<String>, app_id: impl Into<String>, title: impl Into<String>) -> Self {
        let app = app_id.into();
        Self {
            service_id: service_id.into(),
            icon_name: app.clone(),
            app_id: app,
            title: title.into(),
            tooltip: String::new(),
            status: TrayStatus::Active,
            category: "ApplicationStatus".into(),
            menu: Vec::new(),
            badge_count: 0,
        }
    }
}

/// Registry holding active tray icons and open tray context menu state.
#[derive(Debug, Default)]
pub struct SystemTray {
    items: BTreeMap<String, TrayItem>,
    pub open_menu_service: Option<String>,
    pub show_passive: bool,
}

impl SystemTray {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, item: TrayItem) {
        self.items.insert(item.service_id.clone(), item);
    }

    pub fn unregister(&mut self, service_id: &str) -> bool {
        if self.open_menu_service.as_deref() == Some(service_id) {
            self.open_menu_service = None;
        }
        self.items.remove(service_id).is_some()
    }

    pub fn set_status(&mut self, service_id: &str, status: TrayStatus) -> bool {
        if let Some(item) = self.items.get_mut(service_id) {
            item.status = status;
            return true;
        }
        false
    }

    pub fn set_badge(&mut self, service_id: &str, count: u32) -> bool {
        if let Some(item) = self.items.get_mut(service_id) {
            item.badge_count = count;
            return true;
        }
        false
    }

    pub fn visible_items(&self) -> Vec<&TrayItem> {
        self.items
            .values()
            .filter(|i| self.show_passive || i.status != TrayStatus::Passive)
            .collect()
    }

    pub fn toggle_menu(&mut self, service_id: &str) {
        if self.open_menu_service.as_deref() == Some(service_id) {
            self.open_menu_service = None;
        } else if self.items.contains_key(service_id) {
            self.open_menu_service = Some(service_id.to_string());
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 0.9);
        let visible = self.visible_items();
        let mut children = Vec::with_capacity(visible.len());
        for (idx, item) in visible.iter().enumerate() {
            let short = item
                .title
                .chars()
                .take(2)
                .collect::<String>()
                .to_ascii_uppercase();
            let label = if item.badge_count > 0 {
                format!("{short}({})", item.badge_count)
            } else if item.status == TrayStatus::NeedsAttention {
                format!("{short}*")
            } else {
                short
            };
            children.push(Widget::new(
                200 + idx as u64,
                WidgetKind::Button {
                    label,
                    action_id: format!("tray:{}", item.service_id),
                    radii: CornerRadii::PILL,
                },
            ));
        }

        if children.is_empty() {
            children.push(Widget::new(
                299,
                WidgetKind::Label {
                    text: "·".into(),
                    font_size: 11.0,
                    color: on_surface.with_alpha(0.35),
                },
            ));
        }

        Widget::new(
            15,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: Some(ColorRGBA::TRANSPARENT),
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            gap: 4.0,
            align_items: AlignItems::Center,
            ..Default::default()
        })
        .with_children(children)
    }
}
