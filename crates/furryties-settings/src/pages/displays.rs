//! Displays, multi-monitor layout, VRR/HDR, and Night Light UI page.

use crate::schema::DisplaySettings;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_displays_page(display: &DisplaySettings, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let (_, _, cw, ch) = display.total_canvas_bounds();
    let mut widgets = vec![
        Widget::new(
            2001,
            WidgetKind::Label {
                text: format!(
                    "Displays & HDR  •  {} output(s)  •  Virtual Canvas: {}x{}",
                    display.outputs.len(),
                    cw,
                    ch
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
    ];

    for (idx, out) in display.outputs.iter().enumerate() {
        let (lw, lh) = out.logical_size();
        widgets.push(Widget::new(
            2020 + idx as u64,
            WidgetKind::Label {
                text: format!(
                    "{} {}  •  {}x{} @ {:.0}Hz  •  Scale {:.2}x (logical {}x{})  •  VRR: {}  •  HDR: {}",
                    out.name,
                    if out.primary { "[PRIMARY]" } else { "" },
                    out.width,
                    out.height,
                    out.refresh_hz,
                    out.scale,
                    lw,
                    lh,
                    out.vrr.as_str(),
                    if out.hdr_enabled { "ON" } else { "OFF" }
                ),
                font_size: 12.5,
                color: if out.primary { primary } else { on_surface },
            },
        ));
    }

    widgets.push(Widget::new(
        2100,
        WidgetKind::Toggle {
            checked: display.fractional_scaling,
            label: "Wayland Fractional Scaling (wp-fractional-scale-v1)".into(),
            action_id: "settings.display.fractional_scaling".into(),
        },
    ));
    widgets.push(Widget::new(
        2101,
        WidgetKind::Toggle {
            checked: display.tear_free_direct_scanout,
            label: "Fullscreen Direct Scanout (zero-copy gaming frame pacing)".into(),
            action_id: "settings.display.direct_scanout".into(),
        },
    ));
    widgets.push(Widget::new(
        2102,
        WidgetKind::Toggle {
            checked: display.night_light_enabled,
            label: format!(
                "Night Light ({}K, {:02}:00 – {:02}:00)",
                display.night_light_temp_k,
                display.night_light_start_hour,
                display.night_light_end_hour
            ),
            action_id: "settings.display.night_light".into(),
        },
    ));
    widgets.push(Widget::new(
        2103,
        WidgetKind::Slider {
            value: display.night_light_temp_k as f32,
            min: 2000.0,
            max: 6500.0,
            action_id: "settings.display.night_light_temp".into(),
        },
    ));
    widgets.push(Widget::new(
        2104,
        WidgetKind::Button {
            label: "Apply Display Layout".into(),
            action_id: "settings.display.apply".into(),
            radii: CornerRadii::PILL,
        },
    ));
    widgets.push(Widget::new(
        2105,
        WidgetKind::Label {
            text: "Changes synchronize directly with furryties-compositor DRM/KMS outputs.".into(),
            font_size: 11.5,
            color: muted,
        },
    ));

    widgets
}
