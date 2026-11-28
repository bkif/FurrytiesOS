//! Appearance, Matugen HCT theme, and interactive Liquid Glass shader tuner UI page.

use crate::schema::AppearanceSettings;
use crate::tuner::GlassTuner;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::{Direction, Edges, LayoutStyle};
use onyx_ui::math::{ColorRGBA, CornerRadii};
use onyx_ui::widget::{Widget, WidgetKind};

pub fn build_appearance_page(
    appearance: &AppearanceSettings,
    tuner: &GlassTuner,
    theme: &ThemeTokens,
) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let mut preset_buttons = Vec::new();
    for (idx, p) in GlassTuner::presets().iter().enumerate() {
        let marker = if p.id == tuner.active_preset { "• " } else { "" };
        preset_buttons.push(Widget::new(
            1100 + idx as u64,
            WidgetKind::Button {
                label: format!("{marker}{}", p.label),
                action_id: format!("settings.glass.preset.{}", p.id),
                radii: CornerRadii::PILL,
            },
        ));
    }

    let preview_card = Widget::new(
        1150,
        WidgetKind::GlassPanel {
            radii: CornerRadii::uniform(appearance.glass.corner_radius),
            tint_override: Some(ColorRGBA::new(
                appearance.glass.tint_rgba[0],
                appearance.glass.tint_rgba[1],
                appearance.glass.tint_rgba[2],
                appearance.glass.tint_rgba[3],
            )),
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(12.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(vec![
        Widget::new(
            1151,
            WidgetKind::Label {
                text: format!(
                    "Live Liquid Glass Preview  •  Preset: {}  •  Seed: {}",
                    tuner.active_preset, appearance.seed_hex
                ),
                font_size: 13.5,
                color: primary,
            },
        ),
        Widget::new(
            1152,
            WidgetKind::Label {
                text: format!(
                    "Blur {:.1}px  •  IOR {:.2}  •  Chroma {:.4}  •  Alpha {:.2}  •  Corner {:.0}px  •  Rim {:.2}",
                    appearance.glass.blur_radius,
                    appearance.glass.refraction_ior,
                    appearance.glass.chromatic_offset,
                    appearance.glass.tint_rgba[3],
                    appearance.glass.corner_radius,
                    appearance.glass.specular_rim_rgba[3],
                ),
                font_size: 12.0,
                color: on_surface,
            },
        ),
        Widget::new(
            1153,
            WidgetKind::Label {
                text: format!(
                    "Fonts: {} ({:.1}pt) / {} ({:.1}pt)  •  Variant: {}  •  Contrast: {}",
                    appearance.ui_font_family,
                    appearance.ui_font_size_pt,
                    appearance.mono_font_family,
                    appearance.mono_font_size_pt,
                    appearance.scheme_variant.as_str(),
                    appearance.contrast.as_str(),
                ),
                font_size: 11.5,
                color: muted,
            },
        ),
    ]);

    vec![
        Widget::new(
            1001,
            WidgetKind::Label {
                text: "Appearance & Liquid Glass Shader Tuner".into(),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        preview_card,
        Widget::new(
            1010,
            WidgetKind::Toggle {
                checked: appearance.dark_mode,
                label: "Obsidian Dark Mode".into(),
                action_id: "settings.appearance.dark_mode".into(),
            },
        ),
        Widget::new(
            1011,
            WidgetKind::Toggle {
                checked: appearance.extract_seed_from_wallpaper,
                label: "Auto-extract Matugen HCT seed from wallpaper".into(),
                action_id: "settings.appearance.extract_seed".into(),
            },
        ),
        Widget::new(
            1012,
            WidgetKind::Toggle {
                checked: appearance.reduced_motion,
                label: "Reduced Motion (disable spring physics)".into(),
                action_id: "settings.appearance.reduced_motion".into(),
            },
        ),
        Widget::new(
            1020,
            WidgetKind::Label {
                text: format!("Blur Radius: {:.1} px", appearance.glass.blur_radius),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1021,
            WidgetKind::Slider {
                value: appearance.glass.blur_radius,
                min: 0.0,
                max: 64.0,
                action_id: "settings.glass.blur_radius".into(),
            },
        ),
        Widget::new(
            1022,
            WidgetKind::Label {
                text: format!("Refraction Index (IOR): {:.2}", appearance.glass.refraction_ior),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1023,
            WidgetKind::Slider {
                value: appearance.glass.refraction_ior,
                min: 1.0,
                max: 2.2,
                action_id: "settings.glass.refraction_ior".into(),
            },
        ),
        Widget::new(
            1024,
            WidgetKind::Label {
                text: format!("Surface Tint Alpha: {:.2}", appearance.glass.tint_rgba[3]),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1025,
            WidgetKind::Slider {
                value: appearance.glass.tint_rgba[3],
                min: 0.15,
                max: 0.95,
                action_id: "settings.glass.tint_alpha".into(),
            },
        ),
        Widget::new(
            1030,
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
        .with_children(preset_buttons),
    ]
}
