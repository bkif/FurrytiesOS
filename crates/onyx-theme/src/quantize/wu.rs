//! Xiaolin Wu's 3D RGB variance-minimizing color quantizer (1992).
//!
//! Operates over a `33 x 33 x 33` (5-bit per channel) 3D integral-moment table
//! allowing `O(1)` computation of pixel count, channel sums, and sum-of-squares
//! variance for any axis-aligned sub-cube, iteratively bisecting the box with
//! maximum color variance until `max_colors` partitions are produced.

use crate::color::Srgb;
use std::collections::HashMap;

const INDEX_BITS: usize = 5;
const SIDE_LENGTH: usize = (1 << INDEX_BITS) + 1; // 33
const TOTAL_SIZE: usize = SIDE_LENGTH * SIDE_LENGTH * SIDE_LENGTH; // 35,937
const SHIFT: u8 = 8 - INDEX_BITS as u8;

/// Axis-aligned box inside the 3D `33x33x33` quantized RGB histogram.
#[derive(Debug, Clone, Copy, Default)]
pub struct WuBox {
    pub r0: usize,
    pub r1: usize,
    pub g0: usize,
    pub g1: usize,
    pub b0: usize,
    pub b1: usize,
    pub volume: usize,
}

#[derive(Debug, Clone, Copy)]
enum Axis {
    Red,
    Green,
    Blue,
}

/// Full Xiaolin Wu 3D color-space quantizer backed by heap-allocated integral tables.
pub struct QuantizerWu {
    weights: Vec<i64>,
    moments_r: Vec<i64>,
    moments_g: Vec<i64>,
    moments_b: Vec<i64>,
    moments: Vec<f64>,
}

impl QuantizerWu {
    fn new() -> Self {
        Self {
            weights: vec![0; TOTAL_SIZE],
            moments_r: vec![0; TOTAL_SIZE],
            moments_g: vec![0; TOTAL_SIZE],
            moments_b: vec![0; TOTAL_SIZE],
            moments: vec![0.0; TOTAL_SIZE],
        }
    }

    #[inline]
    fn idx(r: usize, g: usize, b: usize) -> usize {
        (r * SIDE_LENGTH + g) * SIDE_LENGTH + b
    }

    /// Quantizes a deduplicated `(Srgb, count)` histogram into up to `max_colors` centroids.
    pub fn quantize_histogram(histogram: &HashMap<Srgb, u32>, max_colors: usize) -> Vec<Srgb> {
        if histogram.is_empty() || max_colors == 0 {
            return Vec::new();
        }
        if histogram.len() <= max_colors {
            let mut entries: Vec<(Srgb, u32)> =
                histogram.iter().map(|(&c, &n)| (c, n)).collect();
            entries.sort_by(|a, b| b.1.cmp(&a.1));
            return entries.into_iter().map(|(c, _)| c).collect();
        }

        let mut wu = Self::new();
        wu.construct_histogram(histogram);
        wu.compute_moments();
        let boxes = wu.create_boxes(max_colors.clamp(1, 256));
        wu.extract_centroids(&boxes)
    }

    fn construct_histogram(&mut self, histogram: &HashMap<Srgb, u32>) {
        for (&color, &count) in histogram {
            if count == 0 {
                continue;
            }
            let r = color.r as i64;
            let g = color.g as i64;
            let b = color.b as i64;
            let c = count as i64;

            let ir = (color.r >> SHIFT) as usize + 1;
            let ig = (color.g >> SHIFT) as usize + 1;
            let ib = (color.b >> SHIFT) as usize + 1;
            let i = Self::idx(ir, ig, ib);

            self.weights[i] += c;
            self.moments_r[i] += r * c;
            self.moments_g[i] += g * c;
            self.moments_b[i] += b * c;
            self.moments[i] += ((r * r + g * g + b * b) as f64) * (c as f64);
        }
    }

    /// Builds 3D prefix sums so any sub-cube sum can be queried in O(1).
    fn compute_moments(&mut self) {
        for r in 1..SIDE_LENGTH {
            let mut area = [0_i64; SIDE_LENGTH];
            let mut area_r = [0_i64; SIDE_LENGTH];
            let mut area_g = [0_i64; SIDE_LENGTH];
            let mut area_b = [0_i64; SIDE_LENGTH];
            let mut area_2 = [0.0_f64; SIDE_LENGTH];

            for g in 1..SIDE_LENGTH {
                let mut line = 0_i64;
                let mut line_r = 0_i64;
                let mut line_g = 0_i64;
                let mut line_b = 0_i64;
                let mut line_2 = 0.0_f64;

                for b in 1..SIDE_LENGTH {
                    let i = Self::idx(r, g, b);
                    line += self.weights[i];
                    line_r += self.moments_r[i];
                    line_g += self.moments_g[i];
                    line_b += self.moments_b[i];
                    line_2 += self.moments[i];

                    area[b] += line;
                    area_r[b] += line_r;
                    area_g[b] += line_g;
                    area_b[b] += line_b;
                    area_2[b] += line_2;

                    let prev = Self::idx(r - 1, g, b);
                    self.weights[i] = self.weights[prev] + area[b];
                    self.moments_r[i] = self.moments_r[prev] + area_r[b];
                    self.moments_g[i] = self.moments_g[prev] + area_g[b];
                    self.moments_b[i] = self.moments_b[prev] + area_b[b];
                    self.moments[i] = self.moments[prev] + area_2[b];
                }
            }
        }
    }

    #[inline]
    fn volume_i64(c: &WuBox, m: &[i64]) -> i64 {
        m[Self::idx(c.r1, c.g1, c.b1)]
            - m[Self::idx(c.r1, c.g1, c.b0)]
            - m[Self::idx(c.r1, c.g0, c.b1)]
            + m[Self::idx(c.r1, c.g0, c.b0)]
            - m[Self::idx(c.r0, c.g1, c.b1)]
            + m[Self::idx(c.r0, c.g1, c.b0)]
            + m[Self::idx(c.r0, c.g0, c.b1)]
            - m[Self::idx(c.r0, c.g0, c.b0)]
    }

    #[inline]
    fn volume_f64(c: &WuBox, m: &[f64]) -> f64 {
        m[Self::idx(c.r1, c.g1, c.b1)]
            - m[Self::idx(c.r1, c.g1, c.b0)]
            - m[Self::idx(c.r1, c.g0, c.b1)]
            + m[Self::idx(c.r1, c.g0, c.b0)]
            - m[Self::idx(c.r0, c.g1, c.b1)]
            + m[Self::idx(c.r0, c.g1, c.b0)]
            + m[Self::idx(c.r0, c.g0, c.b1)]
            - m[Self::idx(c.r0, c.g0, c.b0)]
    }

    #[inline]
    fn bottom(c: &WuBox, axis: Axis, m: &[i64]) -> i64 {
        match axis {
            Axis::Red => {
                -m[Self::idx(c.r0, c.g1, c.b1)]
                    + m[Self::idx(c.r0, c.g1, c.b0)]
                    + m[Self::idx(c.r0, c.g0, c.b1)]
                    - m[Self::idx(c.r0, c.g0, c.b0)]
            }
            Axis::Green => {
                -m[Self::idx(c.r1, c.g0, c.b1)]
                    + m[Self::idx(c.r1, c.g0, c.b0)]
                    + m[Self::idx(c.r0, c.g0, c.b1)]
                    - m[Self::idx(c.r0, c.g0, c.b0)]
            }
            Axis::Blue => {
                -m[Self::idx(c.r1, c.g1, c.b0)]
                    + m[Self::idx(c.r1, c.g0, c.b0)]
                    + m[Self::idx(c.r0, c.g1, c.b0)]
                    - m[Self::idx(c.r0, c.g0, c.b0)]
            }
        }
    }

    #[inline]
    fn top(c: &WuBox, axis: Axis, pos: usize, m: &[i64]) -> i64 {
        match axis {
            Axis::Red => {
                m[Self::idx(pos, c.g1, c.b1)]
                    - m[Self::idx(pos, c.g1, c.b0)]
                    - m[Self::idx(pos, c.g0, c.b1)]
                    + m[Self::idx(pos, c.g0, c.b0)]
            }
            Axis::Green => {
                m[Self::idx(c.r1, pos, c.b1)]
                    - m[Self::idx(c.r1, pos, c.b0)]
                    - m[Self::idx(c.r0, pos, c.b1)]
                    + m[Self::idx(c.r0, pos, c.b0)]
            }
            Axis::Blue => {
                m[Self::idx(c.r1, c.g1, pos)]
                    - m[Self::idx(c.r1, c.g0, pos)]
                    - m[Self::idx(c.r0, c.g1, pos)]
                    + m[Self::idx(c.r0, c.g0, pos)]
            }
        }
    }

    fn variance(&self, c: &WuBox) -> f64 {
        let w = Self::volume_i64(c, &self.weights);
        if w <= 0 {
            return 0.0;
        }
        let dr = Self::volume_i64(c, &self.moments_r) as f64;
        let dg = Self::volume_i64(c, &self.moments_g) as f64;
        let db = Self::volume_i64(c, &self.moments_b) as f64;
        let xx = Self::volume_f64(c, &self.moments);
        (xx - (dr * dr + dg * dg + db * db) / (w as f64)).max(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn maximize(
        &self,
        c: &WuBox,
        axis: Axis,
        first: usize,
        last: usize,
        whole_r: i64,
        whole_g: i64,
        whole_b: i64,
        whole_w: i64,
    ) -> (Option<usize>, f64) {
        let base_r = Self::bottom(c, axis, &self.moments_r);
        let base_g = Self::bottom(c, axis, &self.moments_g);
        let base_b = Self::bottom(c, axis, &self.moments_b);
        let base_w = Self::bottom(c, axis, &self.weights);

        let mut max_score = 0.0_f64;
        let mut cut = None;

        for pos in first..last {
            let half_r = base_r + Self::top(c, axis, pos, &self.moments_r);
            let half_g = base_g + Self::top(c, axis, pos, &self.moments_g);
            let half_b = base_b + Self::top(c, axis, pos, &self.moments_b);
            let half_w = base_w + Self::top(c, axis, pos, &self.weights);

            if half_w <= 0 {
                continue;
            }
            let rem_w = whole_w - half_w;
            if rem_w <= 0 {
                continue;
            }

            let temp1 = ((half_r * half_r + half_g * half_g + half_b * half_b) as f64)
                / (half_w as f64);
            let rr = whole_r - half_r;
            let rg = whole_g - half_g;
            let rb = whole_b - half_b;
            let temp2 = ((rr * rr + rg * rg + rb * rb) as f64) / (rem_w as f64);
            let score = temp1 + temp2;

            if score > max_score {
                max_score = score;
                cut = Some(pos);
            }
        }

        (cut, max_score)
    }

    fn cut(&self, one: &mut WuBox, two: &mut WuBox) -> bool {
        let whole_r = Self::volume_i64(one, &self.moments_r);
        let whole_g = Self::volume_i64(one, &self.moments_g);
        let whole_b = Self::volume_i64(one, &self.moments_b);
        let whole_w = Self::volume_i64(one, &self.weights);

        let (cut_r, max_r) = self.maximize(
            one,
            Axis::Red,
            one.r0 + 1,
            one.r1,
            whole_r,
            whole_g,
            whole_b,
            whole_w,
        );
        let (cut_g, max_g) = self.maximize(
            one,
            Axis::Green,
            one.g0 + 1,
            one.g1,
            whole_r,
            whole_g,
            whole_b,
            whole_w,
        );
        let (cut_b, max_b) = self.maximize(
            one,
            Axis::Blue,
            one.b0 + 1,
            one.b1,
            whole_r,
            whole_g,
            whole_b,
            whole_w,
        );

        let dir = if max_r >= max_g && max_r >= max_b {
            if cut_r.is_none() {
                return false;
            }
            Axis::Red
        } else if max_g >= max_r && max_g >= max_b {
            if cut_g.is_none() {
                return false;
            }
            Axis::Green
        } else {
            if cut_b.is_none() {
                return false;
            }
            Axis::Blue
        };

        two.r1 = one.r1;
        two.g1 = one.g1;
        two.b1 = one.b1;

        match dir {
            Axis::Red => {
                let pos = cut_r.unwrap();
                one.r1 = pos;
                two.r0 = pos;
                two.g0 = one.g0;
                two.b0 = one.b0;
            }
            Axis::Green => {
                let pos = cut_g.unwrap();
                one.g1 = pos;
                two.g0 = pos;
                two.r0 = one.r0;
                two.b0 = one.b0;
            }
            Axis::Blue => {
                let pos = cut_b.unwrap();
                one.b1 = pos;
                two.b0 = pos;
                two.r0 = one.r0;
                two.g0 = one.g0;
            }
        }

        one.volume = (one.r1 - one.r0) * (one.g1 - one.g0) * (one.b1 - one.b0);
        two.volume = (two.r1 - two.r0) * (two.g1 - two.g0) * (two.b1 - two.b0);
        true
    }

    fn create_boxes(&self, max_colors: usize) -> Vec<WuBox> {
        let mut cubes = vec![WuBox::default(); max_colors];
        let mut volume_variance = vec![0.0_f64; max_colors];

        cubes[0] = WuBox {
            r0: 0,
            r1: SIDE_LENGTH - 1,
            g0: 0,
            g1: SIDE_LENGTH - 1,
            b0: 0,
            b1: SIDE_LENGTH - 1,
            volume: (SIDE_LENGTH - 1).pow(3),
        };

        let mut next = 0usize;
        let mut generated = max_colors;

        let mut i = 1usize;
        while i < max_colors {
            let (left, right) = cubes.split_at_mut(i);
            let one = &mut left[next];
            let two = &mut right[0];
            if self.cut(one, two) {
                volume_variance[next] = if one.volume > 1 {
                    self.variance(one)
                } else {
                    0.0
                };
                volume_variance[i] = if two.volume > 1 {
                    self.variance(two)
                } else {
                    0.0
                };
            } else {
                volume_variance[next] = 0.0;
                i -= 1;
            }

            next = 0;
            let mut max_var = volume_variance[0];
            for j in 1..=i {
                if volume_variance[j] > max_var {
                    max_var = volume_variance[j];
                    next = j;
                }
            }
            if max_var <= 0.0 {
                generated = i + 1;
                break;
            }
            i += 1;
        }

        cubes.truncate(generated);
        cubes
    }

    fn extract_centroids(&self, boxes: &[WuBox]) -> Vec<Srgb> {
        let mut out = Vec::with_capacity(boxes.len());
        for c in boxes {
            let w = Self::volume_i64(c, &self.weights);
            if w > 0 {
                let r = (Self::volume_i64(c, &self.moments_r) / w).clamp(0, 255) as u8;
                let g = (Self::volume_i64(c, &self.moments_g) / w).clamp(0, 255) as u8;
                let b = (Self::volume_i64(c, &self.moments_b) / w).clamp(0, 255) as u8;
                out.push(Srgb::new(r, g, b));
            }
        }
        out
    }
}
