//! System Overview tab: CPU total & per-core telemetry, RAM/Swap, percentiles,
//! thermals, fans, battery, and anomaly alerts.

use crate::history::{TelemetryHistory, TimeResolution};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Builds the System Overview Liquid Glass dashboard panel.
pub fn build_overview_panel(
    history: &TelemetryHistory,
    res: TimeResolution,
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let secondary = ColorRGBA::from_hex(&theme.secondary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let cpu_stats = history.cpu_pct.stats(res);
    let mem_stats = history.mem_pct.stats(res);

    let mut children = Vec::new();

    // CPU Card
    let cpu_headline = if let Some(ref hw) = history.latest_hardware {
        format!(
            "CPU  {:.1}%  •  {} MHz  •  gov: {}  •  load {:.2} {:.2} {:.2}",
            hw.cpu.total_usage_percent,
            hw.cpu.avg_freq_mhz,
            hw.cpu.governor,
            hw.cpu.load_avg_1m,
            hw.cpu.load_avg_5m,
            hw.cpu.load_avg_15m
        )
    } else {
        "CPU  — awaiting samples".into()
    };

    let mut cpu_card_children = vec![
        Widget::new(
            1001,
            WidgetKind::Label {
                text: cpu_headline,
                font_size: 14.0,
                color: on_surface,
            },
        ),
        Widget::new(
            1002,
            WidgetKind::Sparkline {
                samples: history.cpu_pct.as_normalized_vec(res, 100.0),
                color: primary,
            },
        ),
        Widget::new(
            1003,
            WidgetKind::Label {
                text: format!(
                    "p50 {:.1}%  •  p95 {:.1}%  •  p99 {:.1}%  •  EMA {:.1}%  •  max {:.1}%",
                    cpu_stats.p50, cpu_stats.p95, cpu_stats.p99, cpu_stats.ema, cpu_stats.max
                ),
                font_size: 11.5,
                color: muted,
            },
        ),
    ];

    if let Some(ref hw) = history.latest_hardware {
        for (idx, core) in hw.cpu.cores.iter().take(16).enumerate() {
            cpu_card_children.push(Widget::new(
                1020 + idx as u64,
                WidgetKind::Label {
                    text: format!(
                        "Core {:02}: {:>5.1}%  ({:>4} MHz)",
                        core.core_id, core.usage_percent, core.freq_mhz
                    ),
                    font_size: 11.5,
                    color: muted,
                },
            ));
        }
    }

    children.push(
        Widget::new(
            1000,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(12.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(cpu_card_children),
    );

    // Memory & Swap Card
    let mem_headline = if let Some(ref hw) = history.latest_hardware {
        let used_gib = hw.memory.used_kib as f64 / (1024.0 * 1024.0);
        let total_gib = hw.memory.total_kib as f64 / (1024.0 * 1024.0);
        let swap_used_gib = hw.memory.swap_used_kib as f64 / (1024.0 * 1024.0);
        let swap_total_gib = hw.memory.swap_total_kib as f64 / (1024.0 * 1024.0);
        format!(
            "Memory  {:.2} / {:.2} GiB ({:.1}%)  •  Swap {:.2} / {:.2} GiB",
            used_gib,
            total_gib,
            hw.memory.usage_percent(),
            swap_used_gib,
            swap_total_gib
        )
    } else {
        "Memory  — awaiting samples".into()
    };

    children.push(
        Widget::new(
            1100,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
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
                1101,
                WidgetKind::Label {
                    text: mem_headline,
                    font_size: 14.0,
                    color: on_surface,
                },
            ),
            Widget::new(
                1102,
                WidgetKind::Sparkline {
                    samples: history.mem_pct.as_normalized_vec(res, 100.0),
                    color: secondary,
                },
            ),
            Widget::new(
                1103,
                WidgetKind::Label {
                    text: format!(
                        "p50 {:.1}%  •  p95 {:.1}%  •  p99 {:.1}%  •  EMA {:.1}%",
                        mem_stats.p50, mem_stats.p95, mem_stats.p99, mem_stats.ema
                    ),
                    font_size: 11.5,
                    color: muted,
                },
            ),
        ]),
    );

    // Thermals, Fans & Battery Card
    let mut env_children = vec![Widget::new(
        1201,
        WidgetKind::Label {
            text: "Thermals, Cooling & Power".into(),
            font_size: 14.0,
            color: on_surface,
        },
    )];

    if let Some(ref th) = history.latest_thermal {
        env_children.push(Widget::new(
            1202,
            WidgetKind::Label {
                text: format!(
                    "Peak {:.1}°C  •  Zones: {}  •  Fans: {}  •  Throttling: {}",
                    th.highest_temp_c,
                    th.zones.len(),
                    th.fans.len(),
                    if th.throttling_detected { "YES" } else { "No" }
                ),
                font_size: 12.0,
                color: tertiary,
            },
        ));
        for (idx, z) in th.zones.iter().take(6).enumerate() {
            env_children.push(Widget::new(
                1210 + idx as u64,
                WidgetKind::Label {
                    text: format!("  {:16} ({:14}) {:>5.1}°C", z.name, z.zone_type, z.temp_celsius),
                    font_size: 11.5,
                    color: muted,
                },
            ));
        }
        for (idx, f) in th.fans.iter().take(4).enumerate() {
            env_children.push(Widget::new(
                1230 + idx as u64,
                WidgetKind::Label {
                    text: format!("  Fan {:16}  {} RPM", f.label, f.rpm),
                    font_size: 11.5,
                    color: muted,
                },
            ));
        }
    } else {
        env_children.push(Widget::new(
            1202,
            WidgetKind::Label {
                text: "Thermal sensors unavailable in current environment.".into(),
                font_size: 12.0,
                color: muted,
            },
        ));
    }

    if let Some(ref bat) = history.latest_battery {
        if bat.present {
            env_children.push(Widget::new(
                1250,
                WidgetKind::Label {
                    text: format!(
                        "Battery {}: {:.0}% ({})  •  {:.1} W  •  {:.2} V",
                        bat.device_name,
                        bat.capacity_percent,
                        bat.status,
                        bat.power_watts,
                        bat.voltage_volts
                    ),
                    font_size: 12.0,
                    color: on_surface,
                },
            ));
        }
    }

    let anomalies = history.detect_anomalies(2.5);
    for (idx, note) in anomalies.iter().take(3).enumerate() {
        env_children.push(Widget::new(
            1270 + idx as u64,
            WidgetKind::Label {
                text: format!("Anomaly: {note}"),
                font_size: 11.5,
                color: tertiary,
            },
        ));
    }

    children.push(
        Widget::new(
            1200,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(12.0),
            gap: 5.0,
            ..Default::default()
        })
        .with_children(env_children),
    );

    Widget::new(
        100,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(8.0),
        gap: 10.0,
        ..Default::default()
    })
    .with_children(children)
}
