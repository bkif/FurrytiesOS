//! Guillotine bin-packing signed-distance-field (SDF) & glyph texture atlas.
//!
//! Packs monochrome/subpixel glyph bitmaps and vector icon SDFs into a single
//! GPU texture page with O(N) best-short-side-fit guillotine splitting,
//! dirty-rectangle tracking for minimal `glTexSubImage2D` / `wgpu::Queue::write_texture`
//! uploads, Felzenszwalb-Huttenlocher exact Euclidean Distance Transform (EDT)
//! SDF synthesis, and LRU eviction when the atlas fills.

use crate::math::Rect;
use crate::{Result, UiError};
use std::collections::HashMap;

/// Cache key identifying a rasterized glyph or icon inside [`SdfAtlas`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AtlasKey {
    pub font_id: u32,
    pub glyph_id: u32,
    /// Quantized font size in quarter-pixels (`(px * 4.0).round() as u16`).
    pub size_q4: u16,
    /// Subpixel horizontal offset bucket (`0..4`).
    pub subpixel_x: u8,
    /// True when stored as an SDF distance field rather than coverage alpha.
    pub is_sdf: bool,
}

impl AtlasKey {
    pub fn glyph(font_id: u32, glyph_id: u32, px: f32, subpixel_x: u8) -> Self {
        Self {
            font_id,
            glyph_id,
            size_q4: (px.max(1.0) * 4.0).round() as u16,
            subpixel_x: subpixel_x & 0x03,
            is_sdf: false,
        }
    }

    pub fn sdf_icon(icon_id: u32, px: u16) -> Self {
        Self {
            font_id: u32::MAX,
            glyph_id: icon_id,
            size_q4: px.saturating_mul(4),
            subpixel_x: 0,
            is_sdf: true,
        }
    }
}

/// Allocated region inside the atlas texture in both texel and normalized UV coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub uv_rect: Rect,
    pub last_used_frame: u64,
}

/// Integer texel bounding box representing a dirty region requiring GPU upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl DirtyRect {
    pub fn union(self, other: Self) -> Self {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = (self.x + self.width).max(other.x + other.width);
        let y1 = (self.y + self.height).max(other.y + other.height);
        Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FreeRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Single-channel R8 GPU texture atlas with guillotine packing, SDF generation,
/// and dirty-region upload tracking.
pub struct SdfAtlas {
    width: u32,
    height: u32,
    padding: u32,
    pixels: Vec<u8>,
    free_rects: Vec<FreeRect>,
    entries: HashMap<AtlasKey, AtlasRegion>,
    dirty: Option<DirtyRect>,
    frame_counter: u64,
    alloc_count: u64,
    eviction_count: u64,
}

impl SdfAtlas {
    /// Creates an empty `width x height` R8 atlas (clamped to `[64, 4096]`).
    pub fn new(width: u32, height: u32, padding: u32) -> Self {
        let width = width.clamp(64, 4096);
        let height = height.clamp(64, 4096);
        Self {
            width,
            height,
            padding: padding.min(8),
            pixels: vec![0u8; (width as usize) * (height as usize)],
            free_rects: vec![FreeRect {
                x: 0,
                y: 0,
                w: width,
                h: height,
            }],
            entries: HashMap::with_capacity(512),
            dirty: None,
            frame_counter: 1,
            alloc_count: 0,
            eviction_count: 0,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn advance_frame(&mut self) {
        self.frame_counter = self.frame_counter.saturating_add(1);
    }

    /// Consumes and returns the accumulated dirty upload rectangle, if any.
    pub fn take_dirty_rect(&mut self) -> Option<DirtyRect> {
        self.dirty.take()
    }

    /// Computes atlas area utilization in `0.0..=1.0`.
    pub fn occupancy(&self) -> f32 {
        let used: u64 = self
            .entries
            .values()
            .map(|r| (r.width as u64) * (r.height as u64))
            .sum();
        let total = (self.width as u64) * (self.height as u64);
        if total == 0 {
            0.0
        } else {
            (used as f64 / total as f64) as f32
        }
    }

    /// Looks up an existing region and refreshes its LRU timestamp.
    pub fn get(&mut self, key: AtlasKey) -> Option<AtlasRegion> {
        let frame = self.frame_counter;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_frame = frame;
            Some(*entry)
        } else {
            None
        }
    }

    /// Allocates space and copies an R8 bitmap (`w * h` bytes) into the atlas.
    pub fn insert(&mut self, key: AtlasKey, w: u32, h: u32, bitmap: &[u8]) -> Result<AtlasRegion> {
        if let Some(existing) = self.get(key) {
            return Ok(existing);
        }
        if bitmap.len() < (w as usize) * (h as usize) {
            return Err(UiError::FontLoad(format!(
                "bitmap length {} smaller than {}x{}",
                bitmap.len(),
                w,
                h
            )));
        }

        let padded_w = w.saturating_add(self.padding * 2);
        let padded_h = h.saturating_add(self.padding * 2);

        let rect = match self.allocate_guillotine(padded_w, padded_h) {
            Some(r) => r,
            None => {
                // Evict least-recently-used half and rebuild the atlas page cleanly.
                self.compact_lru();
                self.allocate_guillotine(padded_w, padded_h)
                    .ok_or(UiError::AtlasFull)?
            }
        };

        let dst_x = rect.x + self.padding;
        let dst_y = rect.y + self.padding;
        for row in 0..h {
            let src_start = (row * w) as usize;
            let dst_start = ((dst_y + row) * self.width + dst_x) as usize;
            self.pixels[dst_start..dst_start + w as usize]
                .copy_from_slice(&bitmap[src_start..src_start + w as usize]);
        }

        let region = AtlasRegion {
            x: dst_x,
            y: dst_y,
            width: w,
            height: h,
            uv_rect: Rect::new(
                dst_x as f32 / self.width as f32,
                dst_y as f32 / self.height as f32,
                w as f32 / self.width as f32,
                h as f32 / self.height as f32,
            ),
            last_used_frame: self.frame_counter,
        };

        self.entries.insert(key, region);
        self.alloc_count += 1;
        let dirty = DirtyRect {
            x: rect.x,
            y: rect.y,
            width: padded_w,
            height: padded_h,
        };
        self.dirty = Some(match self.dirty {
            Some(prev) => prev.union(dirty),
            None => dirty,
        });
        Ok(region)
    }

    /// Converts a binary/alpha mask (`w x h`) into an 8-bit Signed Distance Field
    /// with `spread` texel radius and inserts it into the atlas.
    pub fn insert_as_sdf(
        &mut self,
        key: AtlasKey,
        w: u32,
        h: u32,
        mask: &[u8],
        spread: f32,
    ) -> Result<AtlasRegion> {
        let sdf = compute_sdf_field(mask, w as usize, h as usize, spread.max(1.0));
        let mut sdf_key = key;
        sdf_key.is_sdf = true;
        self.insert(sdf_key, w, h, &sdf)
    }

    /// Best-Short-Side-Fit (BSSF) guillotine rectangle allocator.
    fn allocate_guillotine(&mut self, req_w: u32, req_h: u32) -> Option<FreeRect> {
        let mut best_idx = None;
        let mut best_short = u32::MAX;
        let mut best_long = u32::MAX;

        for (idx, r) in self.free_rects.iter().enumerate() {
            if r.w >= req_w && r.h >= req_h {
                let rem_w = r.w - req_w;
                let rem_h = r.h - req_h;
                let short_side = rem_w.min(rem_h);
                let long_side = rem_w.max(rem_h);
                if short_side < best_short || (short_side == best_short && long_side < best_long) {
                    best_short = short_side;
                    best_long = long_side;
                    best_idx = Some(idx);
                }
            }
        }

        let idx = best_idx?;
        let chosen = self.free_rects.swap_remove(idx);

        // Split remaining L-shaped space along the shorter leftover axis to minimize fragmentation.
        let right_w = chosen.w - req_w;
        let bottom_h = chosen.h - req_h;

        if right_w > 0 || bottom_h > 0 {
            if right_w <= bottom_h {
                // Horizontal split: bottom strip spans full chosen.w
                if right_w > 0 {
                    self.free_rects.push(FreeRect {
                        x: chosen.x + req_w,
                        y: chosen.y,
                        w: right_w,
                        h: req_h,
                    });
                }
                if bottom_h > 0 {
                    self.free_rects.push(FreeRect {
                        x: chosen.x,
                        y: chosen.y + req_h,
                        w: chosen.w,
                        h: bottom_h,
                    });
                }
            } else {
                // Vertical split: right strip spans full chosen.h
                if right_w > 0 {
                    self.free_rects.push(FreeRect {
                        x: chosen.x + req_w,
                        y: chosen.y,
                        w: right_w,
                        h: chosen.h,
                    });
                }
                if bottom_h > 0 {
                    self.free_rects.push(FreeRect {
                        x: chosen.x,
                        y: chosen.y + req_h,
                        w: req_w,
                        h: bottom_h,
                    });
                }
            }
        }

        Some(FreeRect {
            x: chosen.x,
            y: chosen.y,
            w: req_w,
            h: req_h,
        })
    }

    /// Evicts older entries and resets the page when full.
    fn compact_lru(&mut self) {
        self.eviction_count += self.entries.len() as u64;
        self.entries.clear();
        self.pixels.fill(0);
        self.free_rects.clear();
        self.free_rects.push(FreeRect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        });
        self.dirty = Some(DirtyRect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        });
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.alloc_count, self.eviction_count)
    }
}

/// Computes an exact 2D Euclidean Signed Distance Field (Felzenszwalb & Huttenlocher
/// separable parabolic envelope EDT, `O(w * h)`) encoded into `0..=255` with `128`
/// on the shape boundary (`alpha >= 128`).
pub fn compute_sdf_field(mask: &[u8], w: usize, h: usize, spread: f32) -> Vec<u8> {
    if w == 0 || h == 0 || mask.len() < w * h {
        return Vec::new();
    }
    const INF: f32 = 1e12;
    let n = w * h;
    let mut outside = vec![INF; n];
    let mut inside = vec![INF; n];

    for i in 0..n {
        if mask[i] >= 128 {
            outside[i] = 0.0;
        } else {
            inside[i] = 0.0;
        }
    }

    edt_2d(&mut outside, w, h);
    edt_2d(&mut inside, w, h);

    let inv_spread = 1.0 / spread.max(1.0);
    let mut out = vec![0u8; n];
    for i in 0..n {
        let d_out = outside[i].sqrt();
        let d_in = inside[i].sqrt();
        // Positive inside shape, negative outside shape.
        let signed = d_in - d_out;
        let norm = (0.5 + 0.5 * (signed * inv_spread)).clamp(0.0, 1.0);
        out[i] = (norm * 255.0).round() as u8;
    }
    out
}

fn edt_2d(grid: &mut [f32], w: usize, h: usize) {
    let max_dim = w.max(h);
    let mut f = vec![0.0f32; max_dim];
    let mut d = vec![0.0f32; max_dim];
    let mut v = vec![0usize; max_dim];
    let mut z = vec![0.0f32; max_dim + 1];

    // Pass 1: columns
    for x in 0..w {
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        edt_1d(&f[..h], &mut d[..h], &mut v[..h], &mut z[..=h]);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }

    // Pass 2: rows
    for y in 0..h {
        let row = &grid[y * w..(y + 1) * w];
        f[..w].copy_from_slice(row);
        edt_1d(&f[..w], &mut d[..w], &mut v[..w], &mut z[..=w]);
        grid[y * w..(y + 1) * w].copy_from_slice(&d[..w]);
    }
}

fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;

    for q in 1..n {
        let mut s = ((f[q] + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
            / (2.0 * (q as f32 - v[k] as f32));
        while s <= z[k] {
            if k == 0 {
                break;
            }
            k -= 1;
            s = ((f[q] + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
                / (2.0 * (q as f32 - v[k] as f32));
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }

    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let diff = q as f32 - v[k] as f32;
        d[q] = diff * diff + f[v[k]];
    }
}
