//! Real-time hardware telemetry ring buffers and sparkline widgets for the Top Bar.

use furryties_ipc::types::{SystemStatus, ThemeTokens};
use furryties_ui::layout::{AlignItems, Direction, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};
use std::collections::VecDeque;

const MAX_SAMPLES: usize = 64;

/// Bounded ring buffer tracking a single normalized metric (`0.0..=1.0`).
#[derive(Debug, Clone)]
pub struct MetricRing {
    samples: VecDeque<f32>,
    peak: f32,
    ema: f32,
    initialized: bool,
}

impl MetricRing {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(MAX_SAMPLES),
            peak: 0.0,
            ema: 0.0,
            initialized: false,
        }
    }

    pub fn push(&mut self, value: f32) {
        let v = value.clamp(0.0, 1.0);
        if self.samples.len() >= MAX_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(v);
        if v > self.peak {
            self.peak = v;
        }
        if !self.initialized {
            self.ema = v;
            self.initialized = true;
        } else {
            self.ema = self.ema * 0.72 + v * 0.28;
        }
    }

    pub fn latest(&self) -> f32 {
        self.samples.back().copied().unwrap_or(0.0)
    }

    pub fn ema(&self) -> f32 {
        self.ema
    }

    pub fn peak(&self) -> f32 {
        self.peak
    }

    pub fn as_vec(&self) -> Vec<f32> {
        self.samples.iter().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

impl Default for MetricRing {
    fn default() -> Self {
        Self::new()
    }
}

/// Top Bar telemetry sparkline bundle (CPU, RAM, GPU, VRAM, Net RX/TX, Temp).
#[derive(Debug, Default)]
pub struct TopBarTelemetry {
    pub cpu: MetricRing,
    pub ram: MetricRing,
    pub gpu: MetricRing,
    pub vram: MetricRing,
    pub net_rx_kib_s: f64,
    pub net_tx_kib_s: f64,
    pub gpu_temp_c: f32,
    pub compact_mode: bool,
}

impl TopBarTelemetry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_status(&mut self, status: &SystemStatus) {
        self.cpu.push(status.metrics.cpu.total_usage_percent / 100.0);
        self.ram.push(status.metrics.memory.usage_percent() / 100.0);
        self.gpu.push(status.metrics.gpu.utilization_percent / 100.0);
        let vram_ratio = if status.metrics.gpu.vram_total_mib > 0 {
            status.metrics.gpu.vram_used_mib as f32 / status.metrics.gpu.vram_total_mib as f32
        } else {
            0.0
        };
        self.vram.push(vram_ratio);
        self.gpu_temp_c = status.metrics.gpu.temperature_c;
        self.net_rx_kib_s = status.network.rx_bytes_s as f64 / 1024.0;
        self.net_tx_kib_s = status.network.tx_bytes_s as f64 / 1024.0;
    }

    pub fn thermal_warning(&self) -> bool {
        self.gpu_temp_c >= 82.0
    }

    pub fn format_summary(&self) -> String {
        format!(
            "CPU {:>2.0}%  RAM {:>2.0}%  GPU {:>2.0}%  {:.0}°C",
            self.cpu.latest() * 100.0,
            self.ram.latest() * 100.0,
            self.gpu.latest() * 100.0,
            self.gpu_temp_c,
        )
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Widget {
        let primary = ColorRGBA::from_hex(&theme.primary, 1.0);
        let secondary = ColorRGBA::from_hex(&theme.secondary, 1.0);
        let tertiary = if self.thermal_warning() {
            ColorRGBA::from_hex(&theme.error, 1.0)
        } else {
            ColorRGBA::from_hex(&theme.tertiary, 1.0)
        };
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 0.9);

        let mut children = vec![
            Widget::new(
                30,
                WidgetKind::Sparkline {
                    samples: self.cpu.as_vec(),
                    color: primary,
                },
            )
            .with_style(LayoutStyle {
                width: Some(46.0),
                height: Some(18.0),
                ..Default::default()
            }),
            Widget::new(
                31,
                WidgetKind::Sparkline {
                    samples: self.ram.as_vec(),
                    color: secondary,
                },
            )
            .with_style(LayoutStyle {
                width: Some(46.0),
                height: Some(18.0),
                ..Default::default()
            }),
            Widget::new(
                32,
                WidgetKind::Sparkline {
                    samples: self.gpu.as_vec(),
                    color: tertiary,
                },
            )
            .with_style(LayoutStyle {
                width: Some(46.0),
                height: Some(18.0),
                ..Default::default()
            }),
        ];

        if !self.compact_mode {
            children.push(Widget::new(
                33,
                WidgetKind::Label {
                    text: self.format_summary(),
                    font_size: 11.5,
                    color: on_surface,
                },
            ));
        }

        Widget::new(
            29,
            WidgetKind::GlassPanel {
                radii: CornerRadii::PILL,
                tint_override: Some(ColorRGBA::TRANSPARENT),
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            gap: 6.0,
            align_items: AlignItems::Center,
            ..Default::default()
        })
        .with_children(children)
    }
}
