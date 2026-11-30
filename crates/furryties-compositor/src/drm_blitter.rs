//! Pitch-aligned XRGB8888 software/dumb-buffer compositor blitter & damage-rect
//! merger for `furryties-compositor`.
//!
//! Designed for VirtualBox (`vmwgfx`), QEMU (`virtio-gpu`/`bochs-drm`/`qxl`),
//! and legacy KMS dumb buffers where frames are blitted into double-buffered
//! XRGB8888 scanout memory before `drmModeSetCrtc` / `drmModeDirtyFB` presentation.
//! Supports:
//! - Bilinear & nearest-neighbor `cover` (aspect-fill) RGBA8888 -> XRGB8888 video
//!   wallpaper blitting with arbitrary padded scanout pitch
//! - Porter-Duff `SRC_OVER` alpha blending for rounded-rectangle SDF Liquid Glass
//!   overlays with anti-aliased corners and specular Fresnel rim highlights
//! - Clipped rectangle fills, 1 px borders, and merged `drmModeDirtyFB` clip rects

use anyhow::Result;
use furryties_ui::math::Rect;
use serde::{Deserialize, Serialize};

/// Integer damage rectangle compatible with `drm_clip_rect` (`x1, y1, x2, y2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageClipRect {
    pub x1: u32,
    pub y1: u32,
    pub x2: u32,
    pub y2: u32,
}

impl DamageClipRect {
    pub fn new(x1: u32, y1: u32, x2: u32, y2: u32) -> Option<Self> {
        if x2 <= x1 || y2 <= y1 {
            None
        } else {
            Some(Self { x1, y1, x2, y2 })
        }
    }

    pub fn from_rect_clamped(rect: Rect, max_w: u32, max_h: u32) -> Option<Self> {
        let x1 = rect.x.floor().clamp(0.0, max_w as f32) as u32;
        let y1 = rect.y.floor().clamp(0.0, max_h as f32) as u32;
        let x2 = (rect.x + rect.width).ceil().clamp(0.0, max_w as f32) as u32;
        let y2 = (rect.y + rect.height).ceil().clamp(0.0, max_h as f32) as u32;
        Self::new(x1, y1, x2, y2)
    }

    pub fn width(self) -> u32 {
        self.x2.saturating_sub(self.x1)
    }

    pub fn height(self) -> u32 {
        self.y2.saturating_sub(self.y1)
    }

    pub fn area(self) -> u64 {
        u64::from(self.width()) * u64::from(self.height())
    }

    pub fn intersects_or_touches(self, other: Self) -> bool {
        self.x1 <= other.x2 && self.x2 >= other.x1 && self.y1 <= other.y2 && self.y2 >= other.y1
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
            x2: self.x2.max(other.x2),
            y2: self.y2.max(other.y2),
        }
    }
}

/// Coalesces overlapping or excessive damage clips into a compact `drmModeDirtyFB` batch.
#[derive(Debug, Clone, Default)]
pub struct DirtyRectCoalescer {
    pub max_clips: usize,
    pub screen_width: u32,
    pub screen_height: u32,
    clips: Vec<DamageClipRect>,
}

impl DirtyRectCoalescer {
    pub fn new(screen_width: u32, screen_height: u32, max_clips: usize) -> Self {
        Self {
            max_clips: max_clips.max(1),
            screen_width,
            screen_height,
            clips: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.clips.clear();
    }

    pub fn mark_full(&mut self) {
        self.clips.clear();
        if let Some(full) = DamageClipRect::new(0, 0, self.screen_width, self.screen_height) {
            self.clips.push(full);
        }
    }

    pub fn push(&mut self, rect: Rect) {
        let Some(mut incoming) =
            DamageClipRect::from_rect_clamped(rect, self.screen_width, self.screen_height)
        else {
            return;
        };

        let mut merged = true;
        while merged {
            merged = false;
            let mut idx = 0;
            while idx < self.clips.len() {
                if self.clips[idx].intersects_or_touches(incoming) {
                    let other = self.clips.swap_remove(idx);
                    incoming = incoming.union(other);
                    merged = true;
                } else {
                    idx += 1;
                }
            }
        }
        self.clips.push(incoming);

        if self.clips.len() > self.max_clips {
            let mut total = self.clips[0];
            for &c in &self.clips[1..] {
                total = total.union(c);
            }
            self.clips.clear();
            self.clips.push(total);
        }
    }

    pub fn clips(&self) -> &[DamageClipRect] {
        &self.clips
    }

    pub fn take_clips(&mut self) -> Vec<DamageClipRect> {
        std::mem::take(&mut self.clips)
    }
}

/// Mutable view over a pitch-aligned little-endian `XRGB8888` dumb buffer (`[B, G, R, 0xFF]`).
pub struct Xrgb8888Canvas<'a> {
    pub width: u32,
    pub height: u32,
    pub pitch_bytes: usize,
    pub data: &'a mut [u8],
}

impl<'a> Xrgb8888Canvas<'a> {
    /// Constructs a validated mutable canvas view over a dumb buffer mapping.
    pub fn new(width: u32, height: u32, pitch_bytes: usize, data: &'a mut [u8]) -> Result<Self> {
        let min_pitch = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| anyhow::anyhow!("canvas width overflow"))?;
        if pitch_bytes < min_pitch {
            anyhow::bail!(
                "scanout pitch {pitch_bytes} is smaller than width*4 ({min_pitch})"
            );
        }
        let required = pitch_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| anyhow::anyhow!("canvas size overflow"))?;
        if data.len() < required {
            anyhow::bail!(
                "dumb buffer too small: got {} bytes, need at least {required}",
                data.len()
            );
        }
        Ok(Self {
            width,
            height,
            pitch_bytes,
            data,
        })
    }

    /// Clears the entire scanout buffer to a solid RGB color.
    pub fn clear_rgb(&mut self, r: u8, g: u8, b: u8) {
        let px = [b, g, r, 0xFF];
        for y in 0..self.height as usize {
            let row_start = y * self.pitch_bytes;
            let row = &mut self.data[row_start..row_start + (self.width as usize) * 4];
            for chunk in row.chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
        }
    }

    /// Reads the `[R, G, B]` triplet at `(x, y)` if in bounds.
    pub fn get_rgb(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let off = (y as usize) * self.pitch_bytes + (x as usize) * 4;
        Some([self.data[off + 2], self.data[off + 1], self.data[off]])
    }

    /// Blits an `RGBA8888` frame (e.g., decoded live video wallpaper) into the full canvas
    /// using CSS `object-fit: cover` aspect-fill cropping and bilinear interpolation.
    pub fn blit_rgba_cover_bilinear(
        &mut self,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
    ) -> Result<()> {
        if src_w == 0 || src_h == 0 || self.width == 0 || self.height == 0 {
            anyhow::bail!("cannot blit empty source or destination image");
        }
        let expected = (src_w as usize) * (src_h as usize) * 4;
        if src_rgba.len() < expected {
            anyhow::bail!(
                "source RGBA buffer truncated: got {}, expected {}",
                src_rgba.len(),
                expected
            );
        }

        let dst_aspect = self.width as f32 / self.height as f32;
        let src_aspect = src_w as f32 / src_h as f32;

        let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
            let cw = (src_h as f32 * dst_aspect).min(src_w as f32);
            ((src_w as f32 - cw) * 0.5, 0.0, cw, src_h as f32)
        } else {
            let ch = (src_w as f32 / dst_aspect).min(src_h as f32);
            (0.0, (src_h as f32 - ch) * 0.5, src_w as f32, ch)
        };

        let max_sx = (src_w - 1) as f32;
        let max_sy = (src_h - 1) as f32;

        for dy in 0..self.height {
            let v = (dy as f32 + 0.5) / self.height as f32;
            let sy = (crop_y + v * crop_h - 0.5).clamp(0.0, max_sy);
            let y0 = sy.floor() as u32;
            let y1 = (y0 + 1).min(src_h - 1);
            let fy = sy - y0 as f32;

            let row_start = (dy as usize) * self.pitch_bytes;
            for dx in 0..self.width {
                let u = (dx as f32 + 0.5) / self.width as f32;
                let sx = (crop_x + u * crop_w - 0.5).clamp(0.0, max_sx);
                let x0 = sx.floor() as u32;
                let x1 = (x0 + 1).min(src_w - 1);
                let fx = sx - x0 as f32;

                let c00 = sample_rgba(src_rgba, src_w, x0, y0);
                let c10 = sample_rgba(src_rgba, src_w, x1, y0);
                let c01 = sample_rgba(src_rgba, src_w, x0, y1);
                let c11 = sample_rgba(src_rgba, src_w, x1, y1);

                let r = bilerp_u8(c00[0], c10[0], c01[0], c11[0], fx, fy);
                let g = bilerp_u8(c00[1], c10[1], c01[1], c11[1], fx, fy);
                let b = bilerp_u8(c00[2], c10[2], c01[2], c11[2], fx, fy);

                let off = row_start + (dx as usize) * 4;
                self.data[off] = b;
                self.data[off + 1] = g;
                self.data[off + 2] = r;
                self.data[off + 3] = 0xFF;
            }
        }
        Ok(())
    }

    /// Blends an anti-aliased rounded-rectangle Liquid Glass panel with an optional
    /// 1.5 px Fresnel rim highlight directly onto the XRGB8888 canvas.
    pub fn blend_rounded_glass_rect(
        &mut self,
        rect: Rect,
        corner_radius: f32,
        tint_rgba: [f32; 4],
        rim_rgba: [f32; 4],
    ) {
        let Some(clip) = DamageClipRect::from_rect_clamped(rect, self.width, self.height) else {
            return;
        };
        let half_w = rect.width * 0.5;
        let half_h = rect.height * 0.5;
        let cx = rect.x + half_w;
        let cy = rect.y + half_h;
        let radius = corner_radius.clamp(0.0, half_w.min(half_h));

        let tint_r = (tint_rgba[0].clamp(0.0, 1.0) * 255.0) as f32;
        let tint_g = (tint_rgba[1].clamp(0.0, 1.0) * 255.0) as f32;
        let tint_b = (tint_rgba[2].clamp(0.0, 1.0) * 255.0) as f32;
        let tint_a = tint_rgba[3].clamp(0.0, 1.0);

        let rim_r = (rim_rgba[0].clamp(0.0, 1.0) * 255.0) as f32;
        let rim_g = (rim_rgba[1].clamp(0.0, 1.0) * 255.0) as f32;
        let rim_b = (rim_rgba[2].clamp(0.0, 1.0) * 255.0) as f32;
        let rim_a = rim_rgba[3].clamp(0.0, 1.0);

        for y in clip.y1..clip.y2 {
            let py = (y as f32 + 0.5) - cy;
            let row_start = (y as usize) * self.pitch_bytes;
            for x in clip.x1..clip.x2 {
                let px = (x as f32 + 0.5) - cx;
                let sdf = rounded_box_sdf(px, py, half_w, half_h, radius);
                if sdf >= 0.75 {
                    continue;
                }

                // Smooth anti-aliased edge coverage in [0.0, 1.0]
                let coverage = (0.75 - sdf).clamp(0.0, 1.5) / 1.5;
                let effective_a = tint_a * coverage;

                let off = row_start + (x as usize) * 4;
                let dst_b = self.data[off] as f32;
                let dst_g = self.data[off + 1] as f32;
                let dst_r = self.data[off + 2] as f32;

                let mut out_r = tint_r * effective_a + dst_r * (1.0 - effective_a);
                let mut out_g = tint_g * effective_a + dst_g * (1.0 - effective_a);
                let mut out_b = tint_b * effective_a + dst_b * (1.0 - effective_a);

                // Inner specular rim band within [-1.6, 0.25] px of the SDF perimeter
                if rim_a > 0.001 && sdf > -1.6 && sdf < 0.25 {
                    let rim_weight = (1.0 - (sdf + 0.75).abs() / 1.0).clamp(0.0, 1.0) * rim_a * coverage;
                    out_r = rim_r * rim_weight + out_r * (1.0 - rim_weight);
                    out_g = rim_g * rim_weight + out_g * (1.0 - rim_weight);
                    out_b = rim_b * rim_weight + out_b * (1.0 - rim_weight);
                }

                self.data[off] = out_b.round().clamp(0.0, 255.0) as u8;
                self.data[off + 1] = out_g.round().clamp(0.0, 255.0) as u8;
                self.data[off + 2] = out_r.round().clamp(0.0, 255.0) as u8;
                self.data[off + 3] = 0xFF;
            }
        }
    }
}

/// Signed distance to a centered rounded rectangle (`< 0` inside, `> 0` outside).
pub fn rounded_box_sdf(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = px.abs() - (half_w - radius);
    let qy = py.abs() - (half_h - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

#[inline]
fn sample_rgba(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[inline]
fn bilerp_u8(c00: u8, c10: u8, c01: u8, c11: u8, fx: f32, fy: f32) -> u8 {
    let top = c00 as f32 * (1.0 - fx) + c10 as f32 * fx;
    let bot = c01 as f32 * (1.0 - fx) + c11 as f32 * fx;
    (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8
}

/// Double-buffered XRGB8888 swapchain tracker supporting age-aware damage accumulation.
#[derive(Debug, Clone)]
pub struct DumbBufferSwapchain {
    pub width: u32,
    pub height: u32,
    pub pitch_bytes: usize,
    buffers: [Vec<u8>; 2],
    front_idx: usize,
    pub frame_number: u64,
}

impl DumbBufferSwapchain {
    pub fn new(width: u32, height: u32, pitch_alignment: usize) -> Self {
        let align = pitch_alignment.max(4);
        let raw_pitch = (width as usize) * 4;
        let pitch_bytes = raw_pitch.div_ceil(align) * align;
        let total = pitch_bytes * (height as usize);
        Self {
            width,
            height,
            pitch_bytes,
            buffers: [vec![0u8; total], vec![0u8; total]],
            front_idx: 0,
            frame_number: 0,
        }
    }

    pub fn back_index(&self) -> usize {
        1 - self.front_idx
    }

    pub fn front_buffer(&self) -> &[u8] {
        &self.buffers[self.front_idx]
    }

    pub fn back_canvas(&mut self) -> Xrgb8888Canvas<'_> {
        let idx = self.back_index();
        Xrgb8888Canvas {
            width: self.width,
            height: self.height,
            pitch_bytes: self.pitch_bytes,
            data: &mut self.buffers[idx],
        }
    }

    pub fn swap(&mut self) -> u64 {
        self.front_idx = self.back_index();
        self.frame_number += 1;
        self.frame_number
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_rect_coalescer_merges_overlapping_and_caps_count() {
        let mut coalescer = DirtyRectCoalescer::new(1920, 1080, 4);
        coalescer.push(Rect::new(10.0, 10.0, 100.0, 50.0));
        coalescer.push(Rect::new(80.0, 20.0, 100.0, 60.0));
        assert_eq!(coalescer.clips().len(), 1);
        assert_eq!(coalescer.clips()[0], DamageClipRect { x1: 10, y1: 10, x2: 180, y2: 80 });

        for i in 0..6 {
            coalescer.push(Rect::new(300.0 + i as f32 * 200.0, 500.0, 40.0, 40.0));
        }
        assert_eq!(coalescer.clips().len(), 1);
    }

    #[test]
    fn padded_pitch_cover_blit_and_glass_blend_preserve_channels() {
        // 64-byte aligned pitch on a 10x8 canvas => pitch = 64 (> 40)
        let mut swap = DumbBufferSwapchain::new(10, 8, 64);
        assert_eq!(swap.pitch_bytes, 64);

        // 4x2 red/blue horizontal gradient RGBA source
        let mut src = Vec::with_capacity(4 * 2 * 4);
        for _y in 0..2 {
            for x in 0..4 {
                let r = if x < 2 { 200 } else { 20 };
                let b = if x < 2 { 30 } else { 220 };
                src.extend_from_slice(&[r, 100, b, 255]);
            }
        }

        {
            let mut canvas = swap.back_canvas();
            canvas.blit_rgba_cover_bilinear(4, 2, &src).unwrap();
            let left = canvas.get_rgb(1, 4).unwrap();
            let right = canvas.get_rgb(8, 4).unwrap();
            assert!(left[0] > right[0], "expected left red > right red: {left:?} vs {right:?}");
            assert!(right[2] > left[2], "expected right blue > left blue: {left:?} vs {right:?}");

            // Blend semi-transparent white glass panel over center
            canvas.blend_rounded_glass_rect(
                Rect::new(2.0, 2.0, 6.0, 4.0),
                1.5,
                [1.0, 1.0, 1.0, 0.5],
                [1.0, 1.0, 1.0, 0.35],
            );
            let center = canvas.get_rgb(5, 4).unwrap();
            assert!(center[1] > 140, "expected brightened green channel in glass overlay: {center:?}");
        }

        assert_eq!(swap.swap(), 1);
        assert_eq!(swap.front_buffer().len(), 64 * 8);
    }
}
