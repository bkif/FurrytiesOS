//! `onyx-ui` real-time system monitor dashboard with Sparklines and process table.

use crate::history::TelemetryHistory;
use crate::processes::ProcessEntry;
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::{Direction, Edges, LayoutStyle};
use onyx_ui::math::{ColorRGBA, CornerRadii};
use onyx_ui::widget::{Widget, WidgetKind};

pub fn build_monitor_ui(
    history: &TelemetryHistory,
    procs: &[ProcessEntry],
    theme: &ThemeTokens,
) -> Widget {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
    let secondary = ColorRGBA::from_hex(&theme.secondary, 1.0);
    let tertiary = ColorRGBA::from_hex(&theme.tertiary, 1.0);

    let mut children = vec![
        Widget::new(
            10,
            WidgetKind::Label {
                text: "Onyx System Monitor".into(),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            11,
            WidgetKind::Sparkline {
                samples: history.cpu_total.as_vec(),
                color: primary,
            },
        ),
        Widget::new(
            12,
            WidgetKind::Sparkline {
                samples: history.mem_percent.as_vec(),
                color: secondary,
            },
        ),
        Widget::new(
            13,
            WidgetKind::Sparkline {
                samples: history.gpu_util.as_vec(),
                color: tertiary,
            },
        ),
    ];

    for (idx, p) in procs.iter().take(15).enumerate() {
        children.push(Widget::new(
            200 + idx as u64,
            WidgetKind::Label {
                text: format!(
                    "{:>6}  [{}]  {:24}  {:>8} KiB",
                    p.pid, p.state, p.name, p.rss_kib
                ),
                font_size: 12.5,
                color: on_surface,
            },
        ));
    }

    Widget::new(
        1,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(16.0),
        gap: 8.0,
        ..Default::default()
    })
    .with_children(children)
}
