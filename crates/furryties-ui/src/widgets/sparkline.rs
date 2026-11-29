//! Real-time telemetry sparkline widget with min/max/avg/current statistics
//! and normalized screen-space polyline point generation.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparklineStats {
    pub min: f32,
    pub max: f32,
    pub avg: f32,
    pub current: f32,
}

#[derive(Debug, Clone)]
pub struct SparklineWidget {
    pub id: u64,
    pub capacity: usize,
    pub samples: VecDeque<f32>,
    pub color: Option<ColorRGBA>,
}

impl SparklineWidget {
    pub fn new(id: u64, capacity: usize) -> Self {
        let cap = capacity.max(2);
        Self {
            id,
            capacity: cap,
            samples: VecDeque::with_capacity(cap),
            color: None,
        }
    }

    pub fn push(&mut self, sample: f32) {
        if self.samples.len() >= self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    pub fn stats(&self) -> Option<SparklineStats> {
        if self.samples.is_empty() {
            return None;
        }
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f32;
        for &s in &self.samples {
            min = min.min(s);
            max = max.max(s);
            sum += s;
        }
        Some(SparklineStats {
            min,
            max,
            avg: sum / self.samples.len() as f32,
            current: *self.samples.back().unwrap(),
        })
    }

    pub fn polyline(&self, rect: Rect) -> Vec<Vec2> {
        let n = self.samples.len();
        if n == 0 {
            return Vec::new();
        }
        let stats = self.stats().unwrap();
        let range = (stats.max - stats.min).max(1e-4);
        self.samples
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = if n == 1 {
                    rect.x
                } else {
                    rect.x + (i as f32 / (n - 1) as f32) * rect.width
                };
                let norm = ((v - stats.min) / range).clamp(0.0, 1.0);
                let y = rect.y + rect.height * (1.0 - norm);
                Vec2::new(x, y)
            })
            .collect()
    }
}

impl StatefulWidget for SparklineWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let c = self
            .color
            .unwrap_or_else(|| ColorRGBA::from_hex(&ctx.theme.primary, 0.9));
        batch.push_quad(
            rect,
            CornerRadii::uniform(6.0),
            ColorRGBA::from_hex(&ctx.theme.surface_container, 0.45),
            0.0,
            z,
        );
        for pt in self.polyline(rect) {
            batch.push_quad(Rect::new(pt.x, pt.y, 2.0, 2.0), CornerRadii::PILL, c, 0.0, z + 0.1);
        }
    }
}
