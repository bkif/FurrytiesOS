//! GPU & Compute monitoring view with utilization, VRAM, clocks, TDP power draw,
//! temperature sparklines, and explicit hardware-fallback presentation.

use crate::history::{TelemetryHistory, TimeResolution};
use crate::ui::build_state_card;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Builds the GPU & Compute telemetry panel.
pub fn build_gpu_panel(
    history: &TelemetryHistory,
    res: TimeResolution,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let secondary = ColorRGBA::from_hex(&theme.secondary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let mut children = Vec::new();

    if history.is_gpu_fallback() {
        children.push(build_state_card(
            2005,
            "GPU Hardware Fallback",
            "No live NVIDIA NVML or DRM GPU metrics detected. Showing synthetic/fallback readings.",
            tertiary,
            muted,
        ));
    }

    let util_stats = history.gpu_util_pct.stats(res);
    let temp_stats = history.gpu_temp_c.stats(res);
    let power_stats = history.gpu_power_w.stats(res);

    if let Some(ref hw) = history.latest_hardware {
        let g = &hw.gpu;
        let vram_pct = if g.vram_total_mib > 0 {
            (g.vram_used_mib as f64 / g.vram_total_mib as f64) * 100.0
        } else {
            0.0
        };
        let power_pct = if g.power_limit_watts > 0.0 {
            (g.power_draw_watts / g.power_limit_watts) * 100.0
        } else {
            0.0
        };

        children.push(Widget::new(
            2010,
            WidgetKind::Label {
                text: format!(
                    "Adapter: {}  •  Driver: {}",
                    if g.name.is_empty() { "Unknown GPU" } else { &g.name },
                    if g.driver.is_empty() { "none" } else { &g.driver }
                ),
                font_size: 14.5,
                color: on_surface,
            },
        ));
        children.push(Widget::new(
            2011,
            WidgetKind::Label {
                text: format!(
                    "Core Util: {:>5.1}% (p95 {:.1}%)  •  Clocks: {} MHz core / {} MHz mem",
                    g.utilization_percent, util_stats.p95, g.core_clock_mhz, g.mem_clock_mhz
                ),
                font_size: 12.5,
                color: on_surface,
            },
        ));
        children.push(Widget::new(
            2012,
            WidgetKind::Sparkline {
                samples: history.gpu_util_pct.as_normalized_vec(res, 100.0),
                color: primary,
            },
        ));
        children.push(Widget::new(
            2013,
            WidgetKind::Label {
                text: format!(
                    "VRAM: {} / {} MiB ({:.1}%)",
                    g.vram_used_mib, g.vram_total_mib, vram_pct
                ),
                font_size: 12.5,
                color: secondary,
            },
        ));
        children.push(Widget::new(
            2014,
            WidgetKind::Sparkline {
                samples: history.gpu_vram_pct.as_normalized_vec(res, 100.0),
                color: secondary,
            },
        ));
        children.push(Widget::new(
            2015,
            WidgetKind::Label {
                text: format!(
                    "Thermal: {:.1}°C (p95 {:.1}°C, max {:.1}°C)  •  Power: {:.1} / {:.1} W ({:.0}%, avg {:.1} W)",
                    g.temperature_c,
                    temp_stats.p95,
                    temp_stats.max,
                    g.power_draw_watts,
                    g.power_limit_watts,
                    power_pct,
                    power_stats.mean
                ),
                font_size: 12.5,
                color: tertiary,
            },
        ));
        children.push(Widget::new(
            2016,
            WidgetKind::Sparkline {
                samples: history.gpu_temp_c.as_normalized_vec(res, 105.0),
                color: tertiary,
            },
        ));
    } else {
        children.push(Widget::new(
            2020,
            WidgetKind::Label {
                text: "Awaiting first GPU telemetry snapshot.".into(),
                font_size: 13.0,
                color: muted,
            },
        ));
    }

    Widget::new(
        200,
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
    .with_children(children)
}
