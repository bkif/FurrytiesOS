//! Wu 3D color-space box quantizer and perceptual chroma scorer for wallpaper
//! seed color extraction.

use crate::color_space::{Hct, Srgb};
use crate::Result;
use image::{imageops::FilterType, DynamicImage};
use std::path::Path;

const INDEX_BITS: usize = 5;
const SIDE_LEN: usize = (1 << INDEX_BITS) + 1; // 33

/// A quantized color cluster with its pixel population.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuantizedColor {
    pub color: Srgb,
    pub population: u32,
}

/// Extracts the single best perceptual seed color from an image file on disk.
pub fn extract_seed_from_path(path: &Path) -> Result<Srgb> {
    let img = image::open(path)?;
    Ok(extract_seed_from_image(&img))
}

/// Downsamples an image to `128x128`, runs Wu quantization (`max_colors = 64`),
/// and scores clusters by perceptual chroma and population to pick the seed color.
pub fn extract_seed_from_image(img: &DynamicImage) -> Srgb {
    let small = img.resize_exact(128, 128, FilterType::Triangle).to_rgb8();
    let pixels: Vec<Srgb> = small
        .pixels()
        .map(|p| Srgb::new(p[0], p[1], p[2]))
        .collect();
    let clusters = quantize_wu(&pixels, 64);
    score_seed_color(&clusters)
}

/// Scores quantized clusters by perceptual chroma and population, favoring vivid
/// yet well-represented hues over washed-out grays or near-black/white pixels.
pub fn score_seed_color(clusters: &[QuantizedColor]) -> Srgb {
    if clusters.is_empty() {
        return Srgb::new(0x67, 0x50, 0xA4);
    }
    let total_pop: f64 = clusters.iter().map(|c| c.population as f64).sum::<f64>().max(1.0);

    let mut best_color = clusters[0].color;
    let mut best_score = f64::NEG_INFINITY;

    for cluster in clusters {
        let hct = Hct::from_srgb(cluster.color);
        let pop_ratio = cluster.population as f64 / total_pop;
        // Penalize extreme tones and very low chroma.
        let tone_weight = 1.0 - ((hct.tone - 50.0).abs() / 55.0).clamp(0.0, 0.9);
        let chroma_weight = if hct.chroma < 12.0 {
            hct.chroma * 0.25
        } else {
            12.0 + (hct.chroma - 12.0) * 1.15
        };
        let score = (pop_ratio * 70.0) + (chroma_weight * 0.65 * tone_weight);
        if score > best_score {
            best_score = score;
            best_color = cluster.color;
        }
    }

    best_color
}

#[derive(Debug, Clone, Copy, Default)]
struct Box3D {
    r0: usize,
    r1: usize,
    g0: usize,
    g1: usize,
    b0: usize,
    b1: usize,
    vol: usize,
}

struct WuMoments {
    weights: Vec<i64>,
    mr: Vec<i64>,
    mg: Vec<i64>,
    mb: Vec<i64>,
    m2: Vec<f64>,
}

impl WuMoments {
    fn new() -> Self {
        let n = SIDE_LEN * SIDE_LEN * SIDE_LEN;
        Self {
            weights: vec![0; n],
            mr: vec![0; n],
            mg: vec![0; n],
            mb: vec![0; n],
            m2: vec![0.0; n],
        }
    }

    #[inline]
    fn idx(r: usize, g: usize, b: usize) -> usize {
        (r * SIDE_LEN + g) * SIDE_LEN + b
    }

    fn build_histogram(&mut self, pixels: &[Srgb]) {
        let shift = 8 - INDEX_BITS;
        for p in pixels {
            let ir = (p.r as usize >> shift) + 1;
            let ig = (p.g as usize >> shift) + 1;
            let ib = (p.b as usize >> shift) + 1;
            let i = Self::idx(ir, ig, ib);
            self.weights[i] += 1;
            self.mr[i] += p.r as i64;
            self.mg[i] += p.g as i64;
            self.mb[i] += p.b as i64;
            let r = p.r as f64;
            let g = p.g as f64;
            let b = p.b as f64;
            self.m2[i] += r * r + g * g + b * b;
        }

        // Compute 3D prefix sums
        for r in 1..SIDE_LEN {
            let mut area = [0i64; SIDE_LEN];
            let mut area_r = [0i64; SIDE_LEN];
            let mut area_g = [0i64; SIDE_LEN];
            let mut area_b = [0i64; SIDE_LEN];
            let mut area_2 = [0.0f64; SIDE_LEN];

            for g in 1..SIDE_LEN {
                let mut line = 0i64;
                let mut line_r = 0i64;
                let mut line_g = 0i64;
                let mut line_b = 0i64;
                let mut line_2 = 0.0f64;

                for b in 1..SIDE_LEN {
                    let i = Self::idx(r, g, b);
                    let prev = Self::idx(r - 1, g, b);
                    line += self.weights[i];
                    line_r += self.mr[i];
                    line_g += self.mg[i];
                    line_b += self.mb[i];
                    line_2 += self.m2[i];

                    area[b] += line;
                    area_r[b] += line_r;
                    area_g[b] += line_g;
                    area_b[b] += line_b;
                    area_2[b] += line_2;

                    self.weights[i] = self.weights[prev] + area[b];
                    self.mr[i] = self.mr[prev] + area_r[b];
                    self.mg[i] = self.mg[prev] + area_g[b];
                    self.mb[i] = self.mb[prev] + area_b[b];
                    self.m2[i] = self.m2[prev] + area_2[b];
                }
            }
        }
    }

    fn vol(cube: &Box3D, moment: &[i64]) -> i64 {
        moment[Self::idx(cube.r1, cube.g1, cube.b1)]
            - moment[Self::idx(cube.r1, cube.g1, cube.b0)]
            - moment[Self::idx(cube.r1, cube.g0, cube.b1)]
            + moment[Self::idx(cube.r1, cube.g0, cube.b0)]
            - moment[Self::idx(cube.r0, cube.g1, cube.b1)]
            + moment[Self::idx(cube.r0, cube.g1, cube.b0)]
            + moment[Self::idx(cube.r0, cube.g0, cube.b1)]
            - moment[Self::idx(cube.r0, cube.g0, cube.b0)]
    }

    fn vol_f64(cube: &Box3D, moment: &[f64]) -> f64 {
        moment[Self::idx(cube.r1, cube.g1, cube.b1)]
            - moment[Self::idx(cube.r1, cube.g1, cube.b0)]
            - moment[Self::idx(cube.r1, cube.g0, cube.b1)]
            + moment[Self::idx(cube.r1, cube.g0, cube.b0)]
            - moment[Self::idx(cube.r0, cube.g1, cube.b1)]
            + moment[Self::idx(cube.r0, cube.g1, cube.b0)]
            + moment[Self::idx(cube.r0, cube.g0, cube.b1)]
            - moment[Self::idx(cube.r0, cube.g0, cube.b0)]
    }

    fn variance(&self, cube: &Box3D) -> f64 {
        let w = Self::vol(cube, &self.weights) as f64;
        if w <= 0.0 {
            return 0.0;
        }
        let dr = Self::vol(cube, &self.mr) as f64;
        let dg = Self::vol(cube, &self.mg) as f64;
        let db = Self::vol(cube, &self.mb) as f64;
        let xx = Self::vol_f64(cube, &self.m2);
        xx - (dr * dr + dg * dg + db * db) / w
    }

    fn maximize(&self, cube: &Box3D, axis: u8, first: usize, last: usize) -> (f64, Option<usize>) {
        let whole_r = Self::vol(cube, &self.mr) as f64;
        let whole_g = Self::vol(cube, &self.mg) as f64;
        let whole_b = Self::vol(cube, &self.mb) as f64;
        let whole_w = Self::vol(cube, &self.weights) as f64;

        let mut max_val = 0.0;
        let mut cut = None;

        for i in first..last {
            let mut half = *cube;
            match axis {
                0 => half.r1 = i,
                1 => half.g1 = i,
                _ => half.b1 = i,
            }
            let hw = Self::vol(&half, &self.weights) as f64;
            if hw <= 0.0 {
                continue;
            }
            let hr = Self::vol(&half, &self.mr) as f64;
            let hg = Self::vol(&half, &self.mg) as f64;
            let hb = Self::vol(&half, &self.mb) as f64;

            let rw = whole_w - hw;
            if rw <= 0.0 {
                continue;
            }
            let rr = whole_r - hr;
            let rg = whole_g - hg;
            let rb = whole_b - hb;

            let val = (hr * hr + hg * hg + hb * hb) / hw + (rr * rr + rg * rg + rb * rb) / rw;
            if val > max_val {
                max_val = val;
                cut = Some(i);
            }
        }
        (max_val, cut)
    }

    fn cut(&self, set1: &mut Box3D, set2: &mut Box3D) -> bool {
        let (max_r, cut_r) = self.maximize(set1, 0, set1.r0 + 1, set1.r1);
        let (max_g, cut_g) = self.maximize(set1, 1, set1.g0 + 1, set1.g1);
        let (max_b, cut_b) = self.maximize(set1, 2, set1.b0 + 1, set1.b1);

        let (axis, pos) = if max_r >= max_g && max_r >= max_b {
            (0, cut_r)
        } else if max_g >= max_r && max_g >= max_b {
            (1, cut_g)
        } else {
            (2, cut_b)
        };

        let Some(c) = pos else {
            return false;
        };

        *set2 = *set1;
        match axis {
            0 => {
                set1.r1 = c;
                set2.r0 = c;
            }
            1 => {
                set1.g1 = c;
                set2.g0 = c;
            }
            _ => {
                set1.b1 = c;
                set2.b0 = c;
            }
        }
        set1.vol = (set1.r1 - set1.r0) * (set1.g1 - set1.g0) * (set1.b1 - set1.b0);
        set2.vol = (set2.r1 - set2.r0) * (set2.g1 - set2.g0) * (set2.b1 - set2.b0);
        true
    }
}

/// Runs Wu's 3D color-space variance-minimizing quantizer on `pixels`.
pub fn quantize_wu(pixels: &[Srgb], max_colors: usize) -> Vec<QuantizedColor> {
    if pixels.is_empty() || max_colors == 0 {
        return Vec::new();
    }
    let mut moments = WuMoments::new();
    moments.build_histogram(pixels);

    let mut cubes = vec![Box3D::default(); max_colors];
    cubes[0] = Box3D {
        r0: 0,
        r1: SIDE_LEN - 1,
        g0: 0,
        g1: SIDE_LEN - 1,
        b0: 0,
        b1: SIDE_LEN - 1,
        vol: (SIDE_LEN - 1).pow(3),
    };

    let mut vv = vec![0.0f64; max_colors];
    let mut next = 0usize;
    let mut count = 1usize;

    while count < max_colors {
        let mut c1 = cubes[next];
        let mut c2 = Box3D::default();
        if moments.cut(&mut c1, &mut c2) {
            cubes[next] = c1;
            cubes[count] = c2;
            vv[next] = if c1.vol > 1 { moments.variance(&c1) } else { 0.0 };
            vv[count] = if c2.vol > 1 { moments.variance(&c2) } else { 0.0 };
            count += 1;
        } else {
            vv[next] = 0.0;
        }

        let mut best_idx = 0;
        let mut best_var = 0.0;
        for (i, &v) in vv.iter().enumerate().take(count) {
            if v > best_var {
                best_var = v;
                best_idx = i;
            }
        }
        if best_var <= 0.0 {
            break;
        }
        next = best_idx;
    }

    let mut result = Vec::with_capacity(count);
    for cube in cubes.iter().take(count) {
        let w = WuMoments::vol(cube, &moments.weights);
        if w > 0 {
            let r = (WuMoments::vol(cube, &moments.mr) / w).clamp(0, 255) as u8;
            let g = (WuMoments::vol(cube, &moments.mg) / w).clamp(0, 255) as u8;
            let b = (WuMoments::vol(cube, &moments.mb) / w).clamp(0, 255) as u8;
            result.push(QuantizedColor {
                color: Srgb::new(r, g, b),
                population: w as u32,
            });
        }
    }
    result.sort_by(|a, b| b.population.cmp(&a.population));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wu_quantizes_two_distinct_colors() {
        let mut pixels = vec![Srgb::new(220, 40, 60); 500];
        pixels.extend(vec![Srgb::new(30, 180, 240); 500]);
        let clusters = quantize_wu(&pixels, 8);
        assert!(clusters.len() >= 2);
        let seed = score_seed_color(&clusters);
        assert!(seed.r > 150 || seed.b > 150);
    }
}
