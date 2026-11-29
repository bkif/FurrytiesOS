//! Keyboard (XKB), Mouse, Touchpad, and Compositor Keybindings UI page.

use crate::schema::InputSettings;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_keyboard_page(input: &InputSettings, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let mut preset_btns = Vec::new();
    for (idx, preset) in InputSettings::known_keymap_presets().iter().enumerate() {
        let active = preset.layout == input.keymap.layout && preset.variant == input.keymap.variant;
        let mark = if active { "• " } else { "" };
        preset_btns.push(Widget::new(
            3100 + idx as u64,
            WidgetKind::Button {
                label: format!("{mark}{}", preset.label),
                action_id: format!("settings.input.keymap.{}", preset.id),
                radii: CornerRadii::PILL,
            },
        ));
    }

    let mut widgets = vec![
        Widget::new(
            3001,
            WidgetKind::Label {
                text: format!(
                    "Keyboard & Input  •  Active XKB: {}({})  •  Repeat {}Hz / {}ms",
                    input.keymap.layout,
                    if input.keymap.variant.is_empty() {
                        "default"
                    } else {
                        &input.keymap.variant
                    },
                    input.keymap.repeat_rate,
                    input.keymap.repeat_delay_ms
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            3010,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(6.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(preset_btns),
        Widget::new(
            3020,
            WidgetKind::Label {
                text: format!(
                    "XKB Options: {}  •  Pointer Accel: {} ({:+.2})",
                    if input.keymap.options.is_empty() {
                        "none".to_string()
                    } else {
                        input.keymap.options.join(", ")
                    },
                    input.mouse_accel_profile.as_str(),
                    input.mouse_sensitivity
                ),
                font_size: 12.0,
                color: primary,
            },
        ),
        Widget::new(
            3021,
            WidgetKind::Slider {
                value: input.mouse_sensitivity,
                min: -1.0,
                max: 1.0,
                action_id: "settings.input.mouse_sensitivity".into(),
            },
        ),
        Widget::new(
            3022,
            WidgetKind::Toggle {
                checked: input.touchpad_tap_to_click,
                label: "Touchpad Tap-to-Click".into(),
                action_id: "settings.input.tap_to_click".into(),
            },
        ),
        Widget::new(
            3023,
            WidgetKind::Toggle {
                checked: input.touchpad_natural_scroll,
                label: "Touchpad Natural Scrolling".into(),
                action_id: "settings.input.natural_scroll".into(),
            },
        ),
        Widget::new(
            3024,
            WidgetKind::Toggle {
                checked: input.focus_follows_mouse,
                label: "Focus Follows Mouse (compositor sloppy focus)".into(),
                action_id: "settings.input.focus_follows_mouse".into(),
            },
        ),
        Widget::new(
            3030,
            WidgetKind::Label {
                text: "Compositor Keybindings:".into(),
                font_size: 13.0,
                color: on_surface,
            },
        ),
    ];

    for (idx, (action, binding)) in input.keybinds.iter().enumerate() {
        widgets.push(Widget::new(
            3200 + idx as u64,
            WidgetKind::Label {
                text: format!("  {:20} -> {}", action, binding),
                font_size: 11.5,
                color: muted,
            },
        ));
    }

    widgets
}
