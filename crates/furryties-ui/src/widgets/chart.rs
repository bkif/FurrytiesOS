//! Multi-series real-time telemetry chart widget (`Line`, `Area`, `Bar`) with
//! automatic Y-axis scaling, Largest-Triangle-Three-Buckets (LTTB) downsampling,
//! gridlines, and crosshair hover inspection.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Chart rendering mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Line,
    Area,
    Bar,
}

/// Single named data series inside [`TelemetryChart`].
#[derive(Debug, Clone)]
pub struct ChartSeries {
    pub name: String,
    pub unit: String,
    pub color: ColorRGBA,
    pub samples: Vec<f32>,
}

impl ChartSeries {
    pub fn new(name: impl Into<String>, unit: impl Into<String>, color: ColorRGBA) -> Self {
        Self {
            name: name.into(),
            unit: unit.into(),
            color,
            samples: Vec::new(),
        }
    }

    pub fn push_capped(&mut self, value: f32, max_samples: usize) {
        if self.samples.len() >= max_samples.max(1) {
            self.samples.remove(0);
        }
        self.samples.push(value);
    }

    pub fn latest(&self) -> Option<f32> {
        self.samples.last().copied()
    }
}

/// Resolved crosshair inspection point returned on hover.
#[derive(Debug, Clone)]
pub struct ChartHoverInfo {
    pub sample_index: usize,
    pub x_px: f32,
    pub values: Vec<(String, f32, String)>,
}

/// Real-time multi-series GPU telemetry chart used by `furryties-monitor` and `furryties-shell`.
#[derive(Debug, Clone)]
pub struct TelemetryChart {
    pub id: u64,
    pub title: String,
    pub kind: ChartKind,
    pub series: Vec<ChartSeries>,
    pub y_min_override: Option<f32>,
    pub y_max_override: Option<f32>,
    pub grid_rows: usize,
    pub max_render_points: usize,
    pub hover_x: Option<f32>,
}

impl TelemetryChart {
    pub fn new(id: u64, title: impl Into<String>, kind: ChartKind) -> Self {
        Self {
            id,
            title: title.into(),
            kind,
            series: Vec::new(),
            y_min_override: None,
            y_max_override: None,
            grid_rows: 4,
            max_render_points: 120,
            hover_x: None,
        }
    }

    pub fn add_series(&mut self, series: ChartSeries) {
        self.series.push(series);
    }

    /// Computes effective `(y_min, y_max)` bounds across all series with nice headroom.
    pub fn y_bounds(&self) -> (f32, f32) {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for s in &self.series {
            for &v in &s.samples {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            lo = 0.0;
            hi = 100.0;
        }
        let min_y = self.y_min_override.unwrap_or(lo.min(0.0));
        let mut max_y = self.y_max_override.unwrap_or(hi * 1.1);
        if (max_y - min_y).abs() < 1e-4 {
            max_y = min_y + 1.0;
        }
        (min_y, max_y)
    }

    /// Resolves hover crosshair readings for pointer position `pos` within `rect`.
    pub fn inspect_at(&self, pos: Vec2, rect: Rect) -> Option<ChartHoverInfo> {
        let plot = rect.inset(12.0);
        if !plot.contains(pos) || self.series.is_empty() {
            return None;
        }
        let max_len = self.series.iter().map(|s| s.samples.len()).max().unwrap_or(0);
        if max_len == 0 {
            return None;
        }
        let frac = ((pos.x - plot.x) / plot.width.max(1.0)).clamp(0.0, 1.0);
        let idx = ((frac * (max_len - 1) as f32).round() as usize).min(max_len - 1);
        let values = self
            .series
            .iter()
            .filter_map(|s| s.samples.get(idx).map(|&v| (s.name.clone(), v, s.unit.clone())))
            .collect();
        Some(ChartHoverInfo {
            sample_index: idx,
            x_px: plot.x + frac * plot.width,
            values,
        })
    }
}

/// Largest-Triangle-Three-Buckets (LTTB) downsampling preserving visual peaks and valleys
/// when reducing large history buffers down to `threshold` screen columns.
pub fn downsample_lttb(data: &[f32], threshold: usize) -> Vec<f32> {
    let n = data.len();
    if threshold >= n || threshold <= 2 {
        return data.to_vec();
    }

    let mut sampled = Vec::with_capacity(threshold);
    sampled.push(data[0]);

    let bucket_size = (n - 2) as f32 / (threshold - 2) as f32;
    let mut a_idx = 0usize;

    for i in 0..(threshold - 2) {
        let avg_start = (((i + 1) as f32 * bucket_size).floor() as usize + 1).min(n - 1);
        let avg_end = (((i + 2) as f32 * bucket_size).floor() as usize + 1).min(n);
        let mut avg_x = 0.0f32;
        let mut avg_y = 0.0f32;
        let avg_len = (avg_end.saturating_sub(avg_start)).max(1);
        for (j, &val) in data[avg_start..avg_end].iter().enumerate() {
            avg_x += (avg_start + j) as f32;
            avg_y += val;
        }
        avg_x /= avg_len as f32;
        avg_y /= avg_len as f32;

        let range_start = ((i as f32 * bucket_size).floor() as usize + 1).min(n - 1);
        let range_end = (((i + 1) as f32 * bucket_size).floor() as usize + 1).min(n);

        let ax = a_idx as f32;
        let ay = data[a_idx];
        let mut max_area = -1.0f32;
        let mut best_idx = range_start;

        for (offset, &py) in data[range_start..range_end].iter().enumerate() {
            let px = (range_start + offset) as f32;
            let area = ((ax - avg_x) * (py - ay) - (ax - px) * (avg_y - ay)).abs() * 0.5;
            if area > max_area {
                max_area = area;
                best_idx = range_start + offset;
            }
        }

        sampled.push(data[best_idx]);
        a_idx = best_idx;
    }

    sampled.push(data[n - 1]);
    sampled
}

impl StatefulWidget for TelemetryChart {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, CornerRadii::uniform(14.0), ctx.theme.glass, z);
        let plot = rect.inset(12.0);
        if plot.width <= 4.0 || plot.height <= 4.0 {
            return;
        }

        // Horizontal subtle reference gridlines
        let grid_col = ColorRGBA::from_hex(&ctx.theme.outline, 0.16);
        for row in 0..=self.grid_rows.max(1) {
            let gy = plot.y + plot.height * (row as f32 / self.grid_rows.max(1) as f32);
            batch.push_quad(
                Rect::new(plot.x, gy, plot.width, 1.0),
                CornerRadii::ZERO,
                grid_col,
                0.0,
                z + 0.05,
            );
        }

        let (y_min, y_max) = self.y_bounds();
        let inv_span = 1.0 / (y_max - y_min).max(1e-4);

        for (s_idx, series) in self.series.iter().enumerate() {
            if series.samples.is_empty() {
                continue;
            }
            let pts = downsample_lttb(&series.samples, self.max_render_points);
            let n = pts.len();
            let col_w = (plot.width / n.max(1) as f32).max(1.5);
            let z_series = z + 0.1 + s_idx as f32 * 0.05;

            for (i, &val) in pts.iter().enumerate() {
                let norm = ((val - y_min) * inv_span).clamp(0.0, 1.0);
                let x = plot.x + i as f32 * col_w;
                let y = plot.y + plot.height * (1.0 - norm);

                match self.kind {
                    ChartKind::Bar => {
                        let bar = Rect::new(
                            x + 1.0,
                            y,
                            (col_w - 2.0).max(1.5),
                            (plot.y + plot.height - y).max(1.0),
                        );
                        batch.push_quad(bar, CornerRadii::uniform(2.0), series.color, 0.0, z_series);
                    }
                    ChartKind::Area => {
                        let fill = ColorRGBA::new(
                            series.color.r,
                            series.color.g,
                            series.color.b,
                            series.color.a * 0.28,
                        );
                        let area = Rect::new(x, y, col_w + 0.5, (plot.y + plot.height - y).max(1.0));
                        batch.push_quad(area, CornerRadii::ZERO, fill, 0.0, z_series);
                        batch.push_quad(
                            Rect::new(x, y - 1.0, col_w + 0.5, 2.0),
                            CornerRadii::ZERO,
                            series.color,
                            0.0,
                            z_series + 0.02,
                        );
                    }
                    ChartKind::Line => {
                        batch.push_quad(
                            Rect::new(x, y - 1.25, col_w + 0.5, 2.5),
                            CornerRadii::PILL,
                            series.color,
                            0.0,
                            z_series,
                        );
                    }
                }
            }
        }

        if let Some(hx) = self.hover_x {
            if hx >= plot.x && hx <= plot.x + plot.width {
                batch.push_quad(
                    Rect::new(hx, plot.y, 1.0, plot.height),
                    CornerRadii::ZERO,
                    ColorRGBA::from_hex(&ctx.theme.on_surface, 0.45),
                    0.0,
                    z + 0.4,
                );
            }
        }
    }
}
