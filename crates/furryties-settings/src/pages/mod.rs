//! Liquid Glass `furryties-ui` page router and master shell layout for `furryties-settings`.

pub mod about;
pub mod appearance;
pub mod bluetooth;
pub mod displays;
pub mod keyboard;
pub mod network;
pub mod profiles;
pub mod sound;

use crate::schema::FurrytiesSettings;
use crate::search::{search_settings, SettingsPage};
use crate::tuner::GlassTuner;
use about::{build_about_page, SystemAboutInfo};
use furryties_ipc::app_types::ServiceState;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Active UI navigation & search state for `furryties-settings`.
#[derive(Debug, Clone)]
pub struct SettingsUiState {
    pub active_page: SettingsPage,
    pub search_query: String,
    pub service_state: ServiceState<()>,
    pub about_info: SystemAboutInfo,
    pub dirty: bool,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            active_page: SettingsPage::Appearance,
            search_query: String::new(),
            service_state: ServiceState::Ready(()),
            about_info: SystemAboutInfo::probe(),
            dirty: false,
        }
    }
}

/// Builds the full two-pane Liquid Glass `furryties-settings` window widget tree.
pub fn build_settings_ui(
    settings: &FurrytiesSettings,
    tuner: &GlassTuner,
    ui: &SettingsUiState,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);
    let error = ColorRGBA::from_hex(&theme.error, 1.0);

    // Sidebar navigation + instant search box
    let mut sidebar_children = vec![
        Widget::new(
            10,
            WidgetKind::Label {
                text: if ui.dirty {
                    "Furryties Settings • Unsaved".into()
                } else {
                    "Furryties Settings".into()
                },
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            11,
            WidgetKind::TextInput {
                value: ui.search_query.clone(),
                placeholder: "Search settings (blur, keymap, vrr, zram, ollama)...".into(),
                cursor: ui.search_query.len(),
                password: false,
            },
        ),
    ];

    for (idx, &page) in SettingsPage::all().iter().enumerate() {
        let marker = if page == ui.active_page { "• " } else { "" };
        sidebar_children.push(Widget::new(
            20 + idx as u64,
            WidgetKind::Button {
                label: format!("{marker}{}", page.label()),
                action_id: format!("settings.nav.{}", page.slug()),
                radii: CornerRadii::PILL,
            },
        ));
    }

    let sidebar = Widget::new(
        2,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(10.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(sidebar_children);

    // Main content pane with explicit ServiceState handling + search overlay
    let mut content_children = Vec::new();
    match &ui.service_state {
        ServiceState::Loading => {
            content_children.push(Widget::new(
                50,
                WidgetKind::Label {
                    text: "Synchronizing settings with furrytiesd daemon...".into(),
                    font_size: 13.0,
                    color: primary,
                },
            ));
        }
        ServiceState::Empty => {
            content_children.push(Widget::new(
                51,
                WidgetKind::Label {
                    text: "No settings profile loaded; using FurrytiesOS defaults.".into(),
                    font_size: 13.0,
                    color: muted,
                },
            ));
        }
        ServiceState::Error(msg) => {
            content_children.push(Widget::new(
                52,
                WidgetKind::Label {
                    text: format!("Settings Sync Error: {msg}"),
                    font_size: 13.0,
                    color: error,
                },
            ));
        }
        ServiceState::HardwareFallback { reason, .. } => {
            content_children.push(Widget::new(
                53,
                WidgetKind::Label {
                    text: format!("Offline / Local Mode: {reason}"),
                    font_size: 12.0,
                    color: tertiary,
                },
            ));
        }
        ServiceState::Ready(()) => {}
    }

    if !ui.search_query.trim().is_empty() {
        let hits = search_settings(&ui.search_query);
        content_children.push(Widget::new(
            60,
            WidgetKind::Label {
                text: format!(
                    "Search results for '{}' ({} match(es)):",
                    ui.search_query.trim(),
                    hits.len()
                ),
                font_size: 14.0,
                color: primary,
            },
        ));
        if hits.is_empty() {
            content_children.push(Widget::new(
                61,
                WidgetKind::Label {
                    text: "No settings matched your query.".into(),
                    font_size: 12.5,
                    color: muted,
                },
            ));
        } else {
            for (idx, hit) in hits.iter().take(8).enumerate() {
                content_children.push(Widget::new(
                    70 + idx as u64,
                    WidgetKind::Button {
                        label: format!(
                            "[{}] {} — {}",
                            hit.entry.page.label(),
                            hit.entry.title,
                            hit.entry.description
                        ),
                        action_id: format!("settings.jump.{}", hit.entry.page.slug()),
                        radii: CornerRadii::CARD,
                    },
                ));
            }
        }
    } else {
        let page_widgets = match ui.active_page {
            SettingsPage::Appearance => {
                appearance::build_appearance_page(&settings.appearance, tuner, theme)
            }
            SettingsPage::Displays => displays::build_displays_page(&settings.display, theme),
            SettingsPage::Keyboard => keyboard::build_keyboard_page(&settings.input, theme),
            SettingsPage::Network => network::build_network_page(&settings.network, theme),
            SettingsPage::Bluetooth => bluetooth::build_bluetooth_page(&settings.network, theme),
            SettingsPage::Sound => sound::build_sound_page(&settings.audio, theme),
            SettingsPage::Profiles => profiles::build_profiles_page(
                &settings.power,
                &settings.gaming,
                &settings.dev_ai,
                theme,
            ),
            SettingsPage::About => build_about_page(&ui.about_info, theme),
        };
        content_children.extend(page_widgets);
    }

    let content_pane = Widget::new(
        3,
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
    .with_children(content_children);

    Widget::new(
        1,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Row,
        padding: Edges::all(12.0),
        gap: 12.0,
        ..Default::default()
    })
    .with_children(vec![sidebar, content_pane])
}
