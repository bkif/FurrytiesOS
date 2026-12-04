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

use crate::apps::{window_content_rect, AppHandle, AppTheme};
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

    /// Blends an anti-aliased rounded-rectangle Liquid Glass panel onto the XRGB8888 canvas
    /// with a fast 2-pass separable backdrop blur, chromatic vibrancy lift, internal top-edge
    /// luminous sheen, and a directional top-left Fresnel specular rim highlight.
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

        let tint_r = tint_rgba[0].clamp(0.0, 1.0) * 255.0;
        let tint_g = tint_rgba[1].clamp(0.0, 1.0) * 255.0;
        let tint_b = tint_rgba[2].clamp(0.0, 1.0) * 255.0;
        let tint_a = tint_rgba[3].clamp(0.0, 1.0);

        let rim_r = rim_rgba[0].clamp(0.0, 1.0) * 255.0;
        let rim_g = rim_rgba[1].clamp(0.0, 1.0) * 255.0;
        let rim_b = rim_rgba[2].clamp(0.0, 1.0) * 255.0;
        let rim_a = rim_rgba[3].clamp(0.0, 1.0);

        // Compute a fast 2x-downsampled 2-pass separable box blur of the underlying backdrop
        // for translucent glass panels so live video/wallpaper glows softly through the surface.
        let clip_w = clip.width() as usize;
        let clip_h = clip.height() as usize;
        let blur_buf = if clip_w >= 6 && clip_h >= 6 && tint_a < 0.96 {
            let scale: usize = if clip_w * clip_h > 48_000 { 2 } else { 1 };
            let bw = (clip_w / scale).max(1);
            let bh = (clip_h / scale).max(1);
            let mut src = vec![0u8; bw * bh * 3];
            for by in 0..bh {
                let sy = (clip.y1 as usize + by * scale).min(self.height as usize - 1);
                let row = sy * self.pitch_bytes;
                for bx in 0..bw {
                    let sx = (clip.x1 as usize + bx * scale).min(self.width as usize - 1);
                    let off = row + sx * 4;
                    let di = (by * bw + bx) * 3;
                    src[di] = self.data[off + 2];
                    src[di + 1] = self.data[off + 1];
                    src[di + 2] = self.data[off];
                }
            }
            let blur_r = if scale == 2 { 4usize } else { 5usize };
            let blurred = separable_box_blur_rgb(&src, bw, bh, blur_r);
            Some((blurred, bw, bh, scale))
        } else {
            None
        };

        let inv_h = 1.0 / rect.height.max(1.0);

        for y in clip.y1..clip.y2 {
            let py = (y as f32 + 0.5) - cy;
            let local_v = ((y as f32 - rect.y) * inv_h).clamp(0.0, 1.0);
            let top_sheen = (1.0 - local_v).powi(3) * 14.0;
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
                let (bg_r, bg_g, bg_b) = if let Some((ref buf, bw, bh, scale)) = blur_buf {
                    let bx = ((x - clip.x1) as usize / scale).min(bw - 1);
                    let by = ((y - clip.y1) as usize / scale).min(bh - 1);
                    let bi = (by * bw + bx) * 3;
                    let br = buf[bi] as f32;
                    let bg = buf[bi + 1] as f32;
                    let bb = buf[bi + 2] as f32;
                    // Subtle vibrancy/saturation boost (1.24x) so backdrop hues remain luminous
                    let luma = br * 0.2126 + bg * 0.7152 + bb * 0.0722;
                    let sat = 1.24;
                    let vr = (luma + (br - luma) * sat).clamp(0.0, 255.0);
                    let vg = (luma + (bg - luma) * sat).clamp(0.0, 255.0);
                    let vb = (luma + (bb - luma) * sat).clamp(0.0, 255.0);
                    // Blend blurred vibrant backdrop inside AA coverage
                    let dst_r = self.data[off + 2] as f32;
                    let dst_g = self.data[off + 1] as f32;
                    let dst_b = self.data[off] as f32;
                    (
                        vr * coverage + dst_r * (1.0 - coverage),
                        vg * coverage + dst_g * (1.0 - coverage),
                        vb * coverage + dst_b * (1.0 - coverage),
                    )
                } else {
                    (
                        self.data[off + 2] as f32,
                        self.data[off + 1] as f32,
                        self.data[off] as f32,
                    )
                };

                let mut out_r = tint_r * effective_a + bg_r * (1.0 - effective_a) + top_sheen * coverage;
                let mut out_g = tint_g * effective_a + bg_g * (1.0 - effective_a) + top_sheen * coverage;
                let mut out_b = tint_b * effective_a + bg_b * (1.0 - effective_a) + top_sheen * coverage;

                // Directional Fresnel specular rim highlight within [-1.8, 0.3] px of the SDF perimeter:
                // bright top-left edge (~0.28+ specular white/accent) fading to soft bottom-right (~0.08).
                if sdf > -1.8 && sdf < 0.3 {
                    let norm_len = (px * px + py * py).sqrt().max(1e-4);
                    let dir_dot = ((-px / norm_len) * 0.7071 + (-py / norm_len) * 0.7071)
                        .clamp(-1.0, 1.0);
                    let top_left = (dir_dot * 0.5 + 0.5).clamp(0.0, 1.0);
                    let band = (1.0 - (sdf + 0.75).abs() / 1.05).clamp(0.0, 1.0);
                    let base_rim_a = if rim_a > 0.001 {
                        rim_a.max(0.28 * top_left + 0.08 * (1.0 - top_left))
                    } else {
                        0.28 * top_left + 0.08 * (1.0 - top_left)
                    };
                    let rim_weight = band * base_rim_a * (0.45 + 0.55 * top_left) * coverage;
                    let spec_mix = 0.55 * top_left;
                    let sr = rim_r * (1.0 - spec_mix) + 255.0 * spec_mix;
                    let sg = rim_g * (1.0 - spec_mix) + 255.0 * spec_mix;
                    let sb = rim_b * (1.0 - spec_mix) + 255.0 * spec_mix;
                    out_r = sr * rim_weight + out_r * (1.0 - rim_weight);
                    out_g = sg * rim_weight + out_g * (1.0 - rim_weight);
                    out_b = sb * rim_weight + out_b * (1.0 - rim_weight);
                }

                self.data[off] = out_b.round().clamp(0.0, 255.0) as u8;
                self.data[off + 1] = out_g.round().clamp(0.0, 255.0) as u8;
                self.data[off + 2] = out_r.round().clamp(0.0, 255.0) as u8;
                self.data[off + 3] = 0xFF;
            }
        }
    }

    /// Alpha-blends a solid axis-aligned rectangle onto the canvas using Porter-Duff `SRC_OVER`.
    pub fn fill_rect_alpha(&mut self, rect: Rect, rgba: [f32; 4]) {
        let a = rgba[3].clamp(0.0, 1.0);
        if a <= 0.002 {
            return;
        }
        let Some(clip) = DamageClipRect::from_rect_clamped(rect, self.width, self.height) else {
            return;
        };
        let sr = (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u32;
        let sg = (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u32;
        let sb = (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u32;
        let sa = (a * 256.0).round().min(256.0) as u32;
        let inv = 256 - sa;

        for y in clip.y1..clip.y2 {
            let row = (y as usize) * self.pitch_bytes;
            for x in clip.x1..clip.x2 {
                let off = row + (x as usize) * 4;
                let db = self.data[off] as u32;
                let dg = self.data[off + 1] as u32;
                let dr = self.data[off + 2] as u32;
                self.data[off] = ((sb * sa + db * inv) >> 8) as u8;
                self.data[off + 1] = ((sg * sa + dg * inv) >> 8) as u8;
                self.data[off + 2] = ((sr * sa + dr * inv) >> 8) as u8;
                self.data[off + 3] = 0xFF;
            }
        }
    }

    /// Blits an `RGBA8888` surface buffer (e.g., a `zwlr_layer_surface_v1` or `xdg_toplevel`
    /// `wl_shm` surface) at `(dst_x, dst_y)` using Porter-Duff `SRC_OVER` alpha blending.
    /// Out-of-bounds pixels are clipped cleanly without panicking.
    pub fn blit_rgba_src_over(
        &mut self,
        dst_x: i32,
        dst_y: i32,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
        opacity: f32,
    ) {
        let op = opacity.clamp(0.0, 1.0);
        if src_w == 0 || src_h == 0 || self.width == 0 || self.height == 0 || op <= 0.002 {
            return;
        }
        let expected = (src_w as usize).saturating_mul(src_h as usize).saturating_mul(4);
        if src_rgba.len() < expected {
            return;
        }

        let x_start = dst_x.max(0);
        let y_start = dst_y.max(0);
        let x_end = (dst_x.saturating_add(src_w as i32)).min(self.width as i32);
        let y_end = (dst_y.saturating_add(src_h as i32)).min(self.height as i32);
        if x_start >= x_end || y_start >= y_end {
            return;
        }

        let op_u32 = (op * 256.0).round().min(256.0) as u32;
        let src_stride = (src_w as usize) * 4;

        for dy in y_start..y_end {
            let sy = (dy - dst_y) as usize;
            let src_row = &src_rgba[sy * src_stride..(sy + 1) * src_stride];
            let dst_row_base = (dy as usize) * self.pitch_bytes;
            for dx in x_start..x_end {
                let sx_off = ((dx - dst_x) as usize) * 4;
                let sa_raw = src_row[sx_off + 3] as u32;
                if sa_raw == 0 {
                    continue;
                }
                let sa = ((sa_raw * op_u32) + 128) >> 8;
                if sa == 0 {
                    continue;
                }
                let off = dst_row_base + (dx as usize) * 4;
                let sr = src_row[sx_off] as u32;
                let sg = src_row[sx_off + 1] as u32;
                let sb = src_row[sx_off + 2] as u32;
                if sa >= 255 {
                    self.data[off] = sb as u8;
                    self.data[off + 1] = sg as u8;
                    self.data[off + 2] = sr as u8;
                    self.data[off + 3] = 0xFF;
                } else {
                    let inv = 255 - sa;
                    let db = self.data[off] as u32;
                    let dg = self.data[off + 1] as u32;
                    let dr = self.data[off + 2] as u32;
                    self.data[off] = ((sb * sa + db * inv + 127) / 255) as u8;
                    self.data[off + 1] = ((sg * sa + dg * inv + 127) / 255) as u8;
                    self.data[off + 2] = ((sr * sa + dr * inv + 127) / 255) as u8;
                    self.data[off + 3] = 0xFF;
                }
            }
        }
    }

    /// Draws crisp 5x7 bitmap ASCII text at `(x, y)` with integer pixel `scale`.
    pub fn draw_text_5x7(&mut self, x: i32, y: i32, text: &str, scale: u32, rgb: [u8; 3]) {
        let clip = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        self.draw_text_5x7_clipped(x, y, text, scale, rgb, clip);
    }

    /// Draws crisp 5x7 bitmap ASCII text clipped strictly within `clip`.
    pub fn draw_text_5x7_clipped(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        scale: u32,
        rgb: [u8; 3],
        clip: Rect,
    ) {
        let s = scale.max(1) as i32;
        let advance = 6 * s;
        let min_x = clip.x.floor().max(0.0) as i32;
        let min_y = clip.y.floor().max(0.0) as i32;
        let max_x = (clip.x + clip.width).ceil().min(self.width as f32) as i32;
        let max_y = (clip.y + clip.height).ceil().min(self.height as f32) as i32;
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        let mut cursor_x = x;
        for ch in text.chars() {
            if cursor_x >= max_x {
                break;
            }
            let glyph = bitmap_glyph_5x7(ch);
            for (row_idx, &row_bits) in glyph.iter().enumerate() {
                for col_idx in 0..5 {
                    if (row_bits & (1 << (4 - col_idx))) != 0 {
                        let px = cursor_x + col_idx * s;
                        let py = y + (row_idx as i32) * s;
                        for dy in 0..s {
                            let yy = py + dy;
                            if yy < min_y || yy >= max_y {
                                continue;
                            }
                            let row_base = (yy as usize) * self.pitch_bytes;
                            for dx in 0..s {
                                let xx = px + dx;
                                if xx < min_x || xx >= max_x {
                                    continue;
                                }
                                let off = row_base + (xx as usize) * 4;
                                self.data[off] = rgb[2];
                                self.data[off + 1] = rgb[1];
                                self.data[off + 2] = rgb[0];
                                self.data[off + 3] = 0xFF;
                            }
                        }
                    }
                }
            }
            cursor_x = cursor_x.saturating_add(advance);
        }
    }

    /// Draws an outlined white arrow software cursor at `(x, y)` clamped safely within
    /// `0..self.width` and `0..self.height`. Returns the clamped `(cx, cy)` hotspot.
    pub fn draw_software_cursor(&mut self, x: f32, y: f32) -> (u32, u32) {
        let (cx, cy) = clamp_cursor_pos(x, y, self.width, self.height);
        if self.width == 0 || self.height == 0 {
            return (0, 0);
        }

        // 12x16 arrow cursor mask: '#' = dark outline, 'X' = crisp white fill, '.' = transparent.
        const CURSOR_SPRITE: [&str; 16] = [
            "#...........",
            "##..........",
            "#X#.........",
            "#XX#........",
            "#XXX#.......",
            "#XXXX#......",
            "#XXXXX#.....",
            "#XXXXXX#....",
            "#XXXXXXX#...",
            "#XXXXXXXX#..",
            "#XXXXX#####.",
            "#XX#XX#.....",
            "#X#.#XX#....",
            "##..#XX#....",
            "#....#XX#...",
            ".....###....",
        ];

        for (ry, row) in CURSOR_SPRITE.iter().enumerate() {
            let py = cy.saturating_add(ry as u32);
            if py >= self.height {
                break;
            }
            let row_base = (py as usize) * self.pitch_bytes;
            for (rx, ch) in row.bytes().enumerate() {
                if ch == b'.' {
                    continue;
                }
                let px = cx.saturating_add(rx as u32);
                if px >= self.width {
                    break;
                }
                let off = row_base + (px as usize) * 4;
                if ch == b'X' {
                    self.data[off] = 252;
                    self.data[off + 1] = 252;
                    self.data[off + 2] = 255;
                    self.data[off + 3] = 0xFF;
                } else {
                    self.data[off] = 24;
                    self.data[off + 1] = 18;
                    self.data[off + 2] = 16;
                    self.data[off + 3] = 0xFF;
                }
            }
        }
        (cx, cy)
    }
}

/// Clamps a logical cursor coordinate `(x, y)` strictly within `0..width` and `0..height`.
pub fn clamp_cursor_pos(x: f32, y: f32, width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    let fx = if x.is_finite() { x } else { 0.0 };
    let fy = if y.is_finite() { y } else { 0.0 };
    let max_x = width.saturating_sub(1) as f32;
    let max_y = height.saturating_sub(1) as f32;
    (
        fx.round().clamp(0.0, max_x) as u32,
        fy.round().clamp(0.0, max_y) as u32,
    )
}

/// CPU-accessible `RGBA8888` pixel buffer attached to a Wayland `wl_shm` surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShmPixelBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl ShmPixelBuffer {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let needed = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || rgba.len() < needed {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Snapshot of a mapped `xdg_toplevel` window ready for DRM scanout compositing.
#[derive(Debug, Clone)]
pub struct OverlayWindow {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub rect: Rect,
    pub focused: bool,
    pub floating: bool,
    pub fullscreen: bool,
    pub opacity: f32,
    pub buffer: Option<ShmPixelBuffer>,
    pub app: Option<AppHandle>,
}

/// Snapshot of a mapped `zwlr_layer_surface_v1` ready for DRM scanout compositing.
#[derive(Debug, Clone)]
pub struct OverlayLayerSurface {
    pub id: u64,
    pub namespace: String,
    pub plane: crate::wayland::layer_shell::LayerPlane,
    pub rect: Rect,
    pub opacity: f32,
    pub buffer: Option<ShmPixelBuffer>,
}

/// Complete immutable desktop chrome, window, layer-shell, overlay, and cursor snapshot
/// composited on top of the live video wallpaper inside `Xrgb8888Canvas`.
#[derive(Debug, Clone)]
pub struct DesktopOverlaySnapshot {
    pub output_width: u32,
    pub output_height: u32,
    pub active_workspace: u8,
    pub occupied_workspaces_mask: u16,
    pub layout_name: String,
    pub focused_title: String,
    pub clock_hhmm: String,
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub xkb_label: String,
    pub glass_tint: [f32; 4],
    pub glass_rim: [f32; 4],
    pub accent_rgb: [u8; 3],
    pub corner_radius: f32,
    pub dark_mode: bool,
    pub seed_hex: String,
    pub active_wallpaper: String,
    pub windows: Vec<OverlayWindow>,
    pub layer_surfaces: Vec<OverlayLayerSurface>,
    pub launcher_open: bool,
    pub launcher_app: Option<AppHandle>,
    pub control_center_open: bool,
    pub ai_drawer_open: bool,
    pub overview_open: bool,
    pub power_menu_open: bool,
    pub power_app: Option<AppHandle>,
    pub clipboard_open: bool,
    pub calendar_open: bool,
    pub locked: bool,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub cursor_visible: bool,
    pub toast_message: Option<String>,
}

impl DesktopOverlaySnapshot {
    pub fn app_theme(&self) -> AppTheme {
        AppTheme {
            accent_rgb: self.accent_rgb,
            dark_mode: self.dark_mode,
            glass_tint: self.glass_tint,
            glass_rim: self.glass_rim,
            active_wallpaper: self.active_wallpaper.clone(),
            seed_hex: self.seed_hex.clone(),
            xkb_label: self.xkb_label.clone(),
        }
    }
}

/// Action triggered by clicking on the built-in Liquid Glass desktop shell or mapped windows.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellClickAction {
    SwitchWorkspace(u8),
    ToggleLauncher,
    ToggleControlCenter,
    TogglePowerMenu,
    SpawnApp(String),
    DockLaunchApp(String),
    LauncherClick { x: f32, y: f32 },
    PowerMenuClick { x: f32, y: f32 },
    LockSession,
    DismissOverlays,
    FocusWindow(u64),
    CloseWindow(u64),
}

pub const DOCK_ITEMS: [(&str, &str); 7] = [
    ("APPS", "__launcher__"),
    ("TERM", "furryties-term"),
    ("FILE", "furryties-files"),
    ("MON", "furryties-monitor"),
    ("CODE", "furryties-code"),
    ("SET", "furryties-settings"),
    ("PWR", "__power__"),
];

pub fn top_bar_rect(w: u32) -> Rect {
    let margin = 12.0f32;
    Rect::new(margin, 8.0, (w as f32 - margin * 2.0).max(64.0), 34.0)
}

pub fn dock_rect(w: u32, h: u32) -> Rect {
    let item_w = 56.0f32;
    let gap = 8.0f32;
    let pad = 12.0f32;
    let total_w = pad * 2.0 + (DOCK_ITEMS.len() as f32) * item_w + ((DOCK_ITEMS.len() - 1) as f32) * gap;
    let clamped_w = total_w.min((w as f32 - 24.0).max(120.0));
    let x = ((w as f32) - clamped_w) * 0.5;
    let y = (h as f32 - 64.0).max(48.0);
    Rect::new(x, y, clamped_w, 54.0)
}

/// Exact bounding box for Dock item `idx` (`0..DOCK_ITEMS.len()`), shared between rendering and hit-testing.
pub fn dock_item_rect(w: u32, h: u32, idx: usize) -> Rect {
    let dock = dock_rect(w, h);
    let pad = 12.0f32;
    let gap = 8.0f32;
    let count = DOCK_ITEMS.len() as f32;
    let slot_w = ((dock.width - pad * 2.0 - gap * (count - 1.0)) / count).max(28.0);
    let clamped_idx = idx.min(DOCK_ITEMS.len().saturating_sub(1));
    let ix = dock.x + pad + (clamped_idx as f32) * (slot_w + gap);
    Rect::new(ix, dock.y + 7.0, slot_w, 40.0)
}

pub fn launcher_rect(w: u32, h: u32) -> Rect {
    let lw = 540.0f32.min((w as f32 - 48.0).max(220.0));
    let lh = 360.0f32.min((h as f32 - 120.0).max(180.0));
    Rect::new(((w as f32) - lw) * 0.5, ((h as f32) - lh) * 0.36, lw, lh)
}

pub fn power_menu_rect(w: u32, h: u32) -> Rect {
    let pw = 480.0f32.min((w as f32 - 48.0).max(240.0));
    let ph = 180.0f32;
    Rect::new(((w as f32) - pw) * 0.5, ((h as f32) - ph) * 0.44, pw, ph)
}

/// Exact hit-target rectangle for a decorated window's red close dot.
pub fn window_close_button_rect(win_rect: Rect) -> Rect {
    Rect::new(win_rect.x + win_rect.width - 28.0, win_rect.y + 4.0, 24.0, 24.0)
}

fn rect_contains(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
}

/// Hit-tests a pointer click `(x, y)` against active overlays, TopBar workspaces,
/// bottom Dock icons, and Z-sorted mapped application windows.
pub fn hit_test_shell_click(
    x: f32,
    y: f32,
    snap: &DesktopOverlaySnapshot,
) -> Option<ShellClickAction> {
    let w = snap.output_width;
    let h = snap.output_height;

    if snap.power_menu_open {
        let pr = power_menu_rect(w, h);
        if !rect_contains(pr, x, y) {
            return Some(ShellClickAction::DismissOverlays);
        }
        return Some(ShellClickAction::PowerMenuClick { x, y });
    }

    if snap.launcher_open {
        let lr = launcher_rect(w, h);
        if !rect_contains(lr, x, y) {
            return Some(ShellClickAction::DismissOverlays);
        }
        return Some(ShellClickAction::LauncherClick { x, y });
    }

    // TopBar hit-test (workspaces 1..=9 & right telemetry/control-center toggle)
    let bar = top_bar_rect(w);
    if rect_contains(bar, x, y) {
        let ws_start_x = bar.x + 116.0;
        for ws in 1..=9u8 {
            let pill = Rect::new(ws_start_x + ((ws - 1) as f32) * 24.0, bar.y + 5.0, 20.0, 24.0);
            if rect_contains(pill, x, y) {
                return Some(ShellClickAction::SwitchWorkspace(ws));
            }
        }
        if x >= bar.x + bar.width - 240.0 {
            return Some(ShellClickAction::ToggleControlCenter);
        }
        return None;
    }

    // Floating Bottom Dock hit-test using exact shared `dock_item_rect` bounds
    let dock = dock_rect(w, h);
    if rect_contains(dock, x, y) {
        for (idx, (_, target)) in DOCK_ITEMS.iter().enumerate() {
            let ir = dock_item_rect(w, h, idx);
            // Include half-gap horizontal margin so clicks right on borders select nearest item cleanly
            let hit_r = Rect::new(ir.x - 4.0, dock.y, ir.width + 8.0, dock.height);
            if rect_contains(hit_r, x, y) {
                return match *target {
                    "__launcher__" => Some(ShellClickAction::ToggleLauncher),
                    "__power__" => Some(ShellClickAction::TogglePowerMenu),
                    app => Some(ShellClickAction::DockLaunchApp(app.to_string())),
                };
            }
        }
        return None;
    }

    // Mapped windows sorted by exact render Z-order (tiled -> floating -> fullscreen), checked topmost first
    let mut z_windows: Vec<&OverlayWindow> = snap.windows.iter().collect();
    z_windows.sort_by_key(|win| {
        if win.fullscreen {
            2u8
        } else if win.floating {
            1u8
        } else {
            0u8
        }
    });
    for win in z_windows.into_iter().rev() {
        if rect_contains(win.rect, x, y) {
            let close_btn = window_close_button_rect(win.rect);
            if !win.fullscreen && rect_contains(close_btn, x, y) {
                return Some(ShellClickAction::CloseWindow(win.id));
            }
            return Some(ShellClickAction::FocusWindow(win.id));
        }
    }

    None
}

/// Composites mapped layer-shell surfaces, interactive application windows,
/// built-in fallback Liquid Glass TopBar/Dock/Overlays, and the software cursor onto
/// `Xrgb8888Canvas` on top of the live video wallpaper.
pub fn composite_desktop_overlay(
    canvas: &mut Xrgb8888Canvas<'_>,
    snap: &DesktopOverlaySnapshot,
) {
    use crate::wayland::layer_shell::LayerPlane;

    let accent = [
        snap.accent_rgb[0] as f32 / 255.0,
        snap.accent_rgb[1] as f32 / 255.0,
        snap.accent_rgb[2] as f32 / 255.0,
    ];
    let app_theme = snap.app_theme();

    // 1. Background & Bottom layer-shell surfaces with attached `wl_shm` buffers
    for ls in &snap.layer_surfaces {
        if matches!(ls.plane, LayerPlane::Background | LayerPlane::Bottom) {
            if let Some(ref buf) = ls.buffer {
                canvas.blit_rgba_src_over(
                    ls.rect.x.round() as i32,
                    ls.rect.y.round() as i32,
                    buf.width,
                    buf.height,
                    &buf.rgba,
                    ls.opacity,
                );
            }
        }
    }

    // 2. Mapped application windows in Z-order (tiled -> floating -> fullscreen)
    let mut z_windows: Vec<&OverlayWindow> = snap.windows.iter().collect();
    z_windows.sort_by_key(|w| {
        if w.fullscreen {
            2u8
        } else if w.floating {
            1u8
        } else {
            0u8
        }
    });

    for win in &z_windows {
        if let Some(ref buf) = win.buffer {
            canvas.blit_rgba_src_over(
                win.rect.x.round() as i32,
                win.rect.y.round() as i32,
                buf.width,
                buf.height,
                &buf.rgba,
                win.opacity,
            );
        } else {
            // Native Liquid Glass window chrome + live interactive application surface
            let body_tint = [0.06, 0.07, 0.11, (0.90 * win.opacity).clamp(0.1, 0.98)];
            let rim = if win.focused {
                [accent[0], accent[1], accent[2], 0.90]
            } else {
                snap.glass_rim
            };
            let radius = if win.fullscreen { 0.0 } else { snap.corner_radius.min(14.0) };
            canvas.blend_rounded_glass_rect(win.rect, radius, body_tint, rim);

            if !win.fullscreen && win.rect.height > 44.0 && win.rect.width > 120.0 {
                // Header bar
                let header = Rect::new(win.rect.x + 2.0, win.rect.y + 2.0, win.rect.width - 4.0, 28.0);
                canvas.fill_rect_alpha(
                    header,
                    if win.focused {
                        [accent[0] * 0.35 + 0.08, accent[1] * 0.35 + 0.08, accent[2] * 0.35 + 0.12, 0.84]
                    } else {
                        [0.10, 0.11, 0.16, 0.76]
                    },
                );
                let dynamic_title = win
                    .app
                    .as_ref()
                    .map(|a| a.title())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| {
                        if win.title.is_empty() {
                            win.app_id.clone()
                        } else {
                            win.title.clone()
                        }
                    });
                let max_chars = ((win.rect.width - 56.0).max(12.0) / 6.0) as usize;
                let clipped: String = dynamic_title.chars().take(max_chars).collect();
                canvas.draw_text_5x7_clipped(
                    (win.rect.x + 12.0) as i32,
                    (win.rect.y + 11.0) as i32,
                    &clipped,
                    1,
                    [238, 240, 250],
                    header,
                );
                // Red close dot on top-right
                canvas.blend_rounded_glass_rect(
                    Rect::new(win.rect.x + win.rect.width - 22.0, win.rect.y + 9.0, 12.0, 12.0),
                    6.0,
                    [0.92, 0.34, 0.40, 0.94],
                    [1.0, 1.0, 1.0, 0.35],
                );
            }

            // Render real interactive application surface inside the window content rectangle
            let content_rect = window_content_rect(win.rect, win.fullscreen);
            if let Some(ref app) = win.app {
                app.render(canvas, content_rect, &app_theme);
            }
        }
    }

    // 3. Top layer-shell surfaces (`furryties-shell` wl_shm buffers if attached, else built-in fallback)
    let mut has_top_shm_shell = false;
    for ls in &snap.layer_surfaces {
        if ls.plane == LayerPlane::Top {
            if let Some(ref buf) = ls.buffer {
                has_top_shm_shell = true;
                canvas.blit_rgba_src_over(
                    ls.rect.x.round() as i32,
                    ls.rect.y.round() as i32,
                    buf.width,
                    buf.height,
                    &buf.rgba,
                    ls.opacity,
                );
            }
        }
    }

    let any_fullscreen = z_windows.iter().any(|w| w.fullscreen);
    if !has_top_shm_shell && !any_fullscreen {
        render_fallback_topbar_and_dock(canvas, snap, accent);
    }

    // 4. Overlay layer-shell surfaces + built-in interactive overlays (Launcher, Power Menu, etc.)
    let mut has_overlay_shm = false;
    for ls in &snap.layer_surfaces {
        if ls.plane == LayerPlane::Overlay {
            if let Some(ref buf) = ls.buffer {
                has_overlay_shm = true;
                canvas.blit_rgba_src_over(
                    ls.rect.x.round() as i32,
                    ls.rect.y.round() as i32,
                    buf.width,
                    buf.height,
                    &buf.rgba,
                    ls.opacity,
                );
            }
        }
    }

    if !has_overlay_shm {
        render_fallback_overlays(canvas, snap, accent, &app_theme);
    }

    // 5. Crisp software pointer cursor drawn last above every layer
    if snap.cursor_visible {
        canvas.draw_software_cursor(snap.cursor_x, snap.cursor_y);
    }
}

fn render_fallback_topbar_and_dock(
    canvas: &mut Xrgb8888Canvas<'_>,
    snap: &DesktopOverlaySnapshot,
    accent: [f32; 3],
) {
    let w = canvas.width;
    let h = canvas.height;
    let bar = top_bar_rect(w);

    // Liquid Glass TopBar capsule
    let bar_tint = [
        snap.glass_tint[0],
        snap.glass_tint[1],
        snap.glass_tint[2],
        snap.glass_tint[3].max(0.68),
    ];
    canvas.blend_rounded_glass_rect(bar, 12.0, bar_tint, snap.glass_rim);

    // Brand badge on left
    canvas.blend_rounded_glass_rect(
        Rect::new(bar.x + 8.0, bar.y + 5.0, 96.0, 24.0),
        8.0,
        [accent[0], accent[1], accent[2], 0.30],
        [accent[0], accent[1], accent[2], 0.65],
    );
    canvas.draw_text_5x7(
        (bar.x + 16.0) as i32,
        (bar.y + 13.0) as i32,
        "FURRYTIES",
        1,
        [242, 244, 252],
    );

    // Workspaces 1..=9 indicators
    let ws_start_x = bar.x + 116.0;
    for ws in 1..=9u8 {
        let px = ws_start_x + ((ws - 1) as f32) * 24.0;
        if px + 24.0 > bar.x + bar.width - 220.0 {
            break;
        }
        let is_active = ws == snap.active_workspace;
        let is_occupied = (snap.occupied_workspaces_mask & (1u16 << ws)) != 0;
        let pill = Rect::new(px, bar.y + 5.0, 20.0, 24.0);
        if is_active {
            canvas.blend_rounded_glass_rect(
                pill,
                7.0,
                [accent[0], accent[1], accent[2], 0.85],
                [1.0, 1.0, 1.0, 0.45],
            );
        } else if is_occupied {
            canvas.blend_rounded_glass_rect(
                pill,
                7.0,
                [1.0, 1.0, 1.0, 0.16],
                [1.0, 1.0, 1.0, 0.25],
            );
        }
        let label = [b'0' + ws];
        let text_rgb = if is_active {
            [18, 18, 28]
        } else if is_occupied {
            [236, 238, 248]
        } else {
            [156, 162, 180]
        };
        if let Ok(s) = std::str::from_utf8(&label) {
            canvas.draw_text_5x7((px + 7.0) as i32, (bar.y + 13.0) as i32, s, 1, text_rgb);
        }
    }

    // Center active title / layout status
    let center_label = if snap.focused_title.is_empty() {
        format!("DESKTOP  {}", snap.xkb_label)
    } else {
        snap.focused_title.chars().take(28).collect()
    };
    let center_w = (center_label.len() as f32) * 6.0;
    let center_x = bar.x + (bar.width - center_w) * 0.5;
    if center_x > ws_start_x + 220.0 && center_x + center_w < bar.x + bar.width - 230.0 {
        canvas.draw_text_5x7(
            center_x as i32,
            (bar.y + 13.0) as i32,
            &center_label,
            1,
            [228, 232, 245],
        );
    }

    // Right status telemetry (layout, CPU%, RAM%, clock)
    let right_str = format!(
        "{}  CPU {:02.0}%  RAM {:02.0}%  {}",
        snap.layout_name,
        snap.cpu_pct.clamp(0.0, 100.0),
        snap.mem_pct.clamp(0.0, 100.0),
        snap.clock_hhmm,
    );
    let right_w = (right_str.len() as f32) * 6.0;
    let right_x = (bar.x + bar.width - right_w - 14.0).max(bar.x + 12.0);
    canvas.draw_text_5x7(
        right_x as i32,
        (bar.y + 13.0) as i32,
        &right_str,
        1,
        [238, 242, 252],
    );

    // Floating Bottom Dock capsule
    let dock = dock_rect(w, h);
    canvas.blend_rounded_glass_rect(dock, 16.0, bar_tint, snap.glass_rim);

    let focused_app_id = snap
        .windows
        .iter()
        .find(|win| win.focused)
        .map(|win| win.app_id.as_str());

    for (idx, (label, target)) in DOCK_ITEMS.iter().enumerate() {
        let item_rect = dock_item_rect(w, h, idx);
        let active_item = (*target == "__launcher__" && snap.launcher_open)
            || (*target == "__power__" && snap.power_menu_open)
            || focused_app_id == Some(*target);
        let has_running = snap.windows.iter().any(|win| win.app_id == *target);
        let item_tint = if active_item {
            [accent[0], accent[1], accent[2], 0.78]
        } else if *target == "__power__" {
            [0.78, 0.24, 0.30, 0.42]
        } else if has_running {
            [1.0, 1.0, 1.0, 0.22]
        } else {
            [1.0, 1.0, 1.0, 0.12]
        };
        canvas.blend_rounded_glass_rect(item_rect, 10.0, item_tint, [1.0, 1.0, 1.0, 0.24]);
        let lw = (label.len() as f32) * 6.0;
        let tx = item_rect.x + ((item_rect.width - lw) * 0.5).max(2.0);
        let fg = if active_item { [16, 16, 24] } else { [240, 242, 250] };
        canvas.draw_text_5x7(tx as i32, (dock.y + 23.0) as i32, label, 1, fg);
        if has_running {
            canvas.fill_rect_alpha(
                Rect::new(item_rect.x + item_rect.width * 0.5 - 6.0, item_rect.y + item_rect.height - 4.0, 12.0, 2.0),
                [accent[0], accent[1], accent[2], 0.95],
            );
        }
    }
}

fn render_fallback_overlays(
    canvas: &mut Xrgb8888Canvas<'_>,
    snap: &DesktopOverlaySnapshot,
    accent: [f32; 3],
    app_theme: &AppTheme,
) {
    let w = canvas.width;
    let h = canvas.height;
    let panel_tint = [0.06, 0.07, 0.12, 0.88];

    if snap.overview_open {
        canvas.fill_rect_alpha(Rect::new(0.0, 0.0, w as f32, h as f32), [0.02, 0.03, 0.06, 0.55]);
        let header_r = Rect::new((w as f32 - 360.0) * 0.5, 56.0, 360.0, 38.0);
        canvas.blend_rounded_glass_rect(header_r, 12.0, panel_tint, snap.glass_rim);
        canvas.draw_text_5x7(
            (header_r.x + 20.0) as i32,
            (header_r.y + 15.0) as i32,
            "WINDOW OVERVIEW  SUPER+TAB / ESC",
            1,
            [242, 245, 255],
        );
    }

    if snap.launcher_open {
        let lr = launcher_rect(w, h);
        if let Some(ref launcher) = snap.launcher_app {
            launcher.render(canvas, lr, app_theme);
        } else {
            let fallback = crate::apps::launcher::LauncherApp::new();
            crate::apps::InteractiveApp::render(&fallback, canvas, lr, app_theme);
        }
    }

    if snap.control_center_open {
        let cc = Rect::new((w as f32 - 336.0).max(16.0), 52.0, 320.0, 196.0);
        canvas.blend_rounded_glass_rect(cc, 16.0, panel_tint, snap.glass_rim);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 16.0) as i32, "CONTROL CENTER", 2, [242, 245, 255]);
        let cpu_s = format!("CPU LOAD:  {:02.0}%", snap.cpu_pct.clamp(0.0, 100.0));
        let mem_s = format!("MEMORY:    {:02.0}%", snap.mem_pct.clamp(0.0, 100.0));
        let kb_s = format!("KEYMAP:    {}", snap.xkb_label);
        let ws_s = format!("WORKSPACE: {} ({})", snap.active_workspace, snap.layout_name);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 52.0) as i32, &cpu_s, 1, [218, 226, 248]);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 74.0) as i32, &mem_s, 1, [218, 226, 248]);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 96.0) as i32, &kb_s, 1, [218, 226, 248]);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 118.0) as i32, &ws_s, 1, [218, 226, 248]);
        canvas.draw_text_5x7((cc.x + 16.0) as i32, (cc.y + 156.0) as i32, "SUPER+C OR ESC TO CLOSE", 1, snap.accent_rgb);
    }

    if snap.ai_drawer_open {
        let ai = Rect::new((w as f32 - 356.0).max(16.0), 52.0, 340.0, 220.0);
        canvas.blend_rounded_glass_rect(ai, 16.0, panel_tint, [accent[0], accent[1], accent[2], 0.7]);
        canvas.draw_text_5x7((ai.x + 16.0) as i32, (ai.y + 16.0) as i32, "AI ASSISTANT", 2, [242, 245, 255]);
        canvas.draw_text_5x7((ai.x + 16.0) as i32, (ai.y + 56.0) as i32, "LOCAL OLLAMA + GEMINI READY", 1, [196, 208, 238]);
        canvas.draw_text_5x7((ai.x + 16.0) as i32, (ai.y + 82.0) as i32, "PRESS SUPER+A OR ESC TO CLOSE", 1, snap.accent_rgb);
    }

    if snap.clipboard_open || snap.calendar_open {
        let title = if snap.clipboard_open {
            "CLIPBOARD HISTORY  (SUPER+V)"
        } else {
            "CALENDAR & MEDIA  (SUPER+N)"
        };
        let pop = Rect::new((w as f32 - 320.0) * 0.5, 54.0, 320.0, 110.0);
        canvas.blend_rounded_glass_rect(pop, 14.0, panel_tint, snap.glass_rim);
        canvas.draw_text_5x7((pop.x + 16.0) as i32, (pop.y + 20.0) as i32, title, 1, [242, 245, 255]);
        canvas.draw_text_5x7((pop.x + 16.0) as i32, (pop.y + 52.0) as i32, "READY  (ESC TO DISMISS)", 1, [186, 198, 228]);
    }

    if snap.power_menu_open {
        let pr = power_menu_rect(w, h);
        canvas.fill_rect_alpha(Rect::new(0.0, 0.0, w as f32, h as f32), [0.02, 0.02, 0.05, 0.52]);
        if let Some(ref pwr) = snap.power_app {
            pwr.render(canvas, pr, app_theme);
        } else {
            let fallback = crate::apps::power::PowerMenuApp::new();
            crate::apps::InteractiveApp::render(&fallback, canvas, pr, app_theme);
        }
    }

    if let Some(ref msg) = snap.toast_message {
        let tw = ((msg.len() as f32) * 6.0 + 32.0).clamp(160.0, (w as f32 - 32.0).max(160.0));
        let tr = Rect::new((w as f32 - tw) * 0.5, 50.0, tw, 30.0);
        canvas.blend_rounded_glass_rect(tr, 10.0, [0.08, 0.10, 0.16, 0.88], [accent[0], accent[1], accent[2], 0.75]);
        canvas.draw_text_5x7((tr.x + 16.0) as i32, (tr.y + 11.0) as i32, msg, 1, [242, 246, 255]);
    }

    if snap.locked {
        canvas.fill_rect_alpha(Rect::new(0.0, 0.0, w as f32, h as f32), [0.04, 0.05, 0.09, 0.78]);
        let card = Rect::new((w as f32 - 340.0) * 0.5, (h as f32 - 140.0) * 0.42, 340.0, 140.0);
        canvas.blend_rounded_glass_rect(card, 20.0, panel_tint, snap.glass_rim);
        canvas.draw_text_5x7((card.x + 110.0) as i32, (card.y + 32.0) as i32, &snap.clock_hhmm, 4, [248, 250, 255]);
        canvas.draw_text_5x7((card.x + 56.0) as i32, (card.y + 92.0) as i32, "SESSION LOCKED  (PRESS ESC)", 1, snap.accent_rgb);
    }
}

/// Embedded full printable 5x7 ASCII bitmap font (uppercase, lowercase, digits, punctuation,
/// and Swiss-French Latin-1 accented fallback glyphs; each byte stores 5 pixels in bits 4..=0).
fn bitmap_glyph_5x7(ch: char) -> [u8; 7] {
    let norm = match ch {
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'à' | 'â' | 'ä' | 'ã' => 'a',
        'À' | 'Â' | 'Ä' => 'A',
        'ç' => 'c',
        'Ç' => 'C',
        'ù' | 'û' | 'ü' => 'u',
        'Ù' | 'Û' | 'Ü' => 'U',
        'ô' | 'ö' | 'õ' => 'o',
        'Ô' | 'Ö' => 'O',
        'î' | 'ï' => 'i',
        'ñ' => 'n',
        '€' => 'E',
        other => other,
    };
    match norm {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        'a' => [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F],
        'b' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E],
        'c' => [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E],
        'd' => [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'e' => [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E],
        'f' => [0x06, 0x08, 0x1C, 0x08, 0x08, 0x08, 0x08],
        'g' => [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E],
        'h' => [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x11],
        'i' => [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E],
        'j' => [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C],
        'k' => [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12],
        'l' => [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'm' => [0x00, 0x00, 0x1A, 0x15, 0x15, 0x15, 0x15],
        'n' => [0x00, 0x00, 0x1E, 0x11, 0x11, 0x11, 0x11],
        'o' => [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0x00, 0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10],
        'q' => [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x01],
        'r' => [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10],
        's' => [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E],
        't' => [0x08, 0x08, 0x1E, 0x08, 0x08, 0x09, 0x06],
        'u' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D],
        'v' => [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'w' => [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A],
        'x' => [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11],
        'y' => [0x00, 0x11, 0x11, 0x0F, 0x01, 0x11, 0x0E],
        'z' => [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '"' => [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '*' => [0x00, 0x0A, 0x04, 0x1F, 0x04, 0x0A, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        ';' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        '\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '`' => [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00],
        '{' => [0x06, 0x04, 0x04, 0x08, 0x04, 0x04, 0x06],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '}' => [0x0C, 0x04, 0x04, 0x02, 0x04, 0x04, 0x0C],
        '~' => [0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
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

/// Fast 2-pass separable RGB box blur (Gaussian approximation) used by the software
/// Liquid Glass blitter to refract live wallpaper content softly behind glass surfaces.
fn separable_box_blur_rgb(src: &[u8], width: usize, height: usize, radius: usize) -> Vec<u8> {
    let expected = width.saturating_mul(height).saturating_mul(3);
    if width == 0 || height == 0 || radius == 0 || src.len() < expected {
        return src.to_vec();
    }
    let r = radius as isize;
    let denom = (radius * 2 + 1) as u32;
    let max_x = width as isize - 1;
    let max_y = height as isize - 1;

    let mut cur = src[..expected].to_vec();
    let mut horiz = vec![0u8; expected];
    let mut next = vec![0u8; expected];

    for _pass in 0..2 {
        // Horizontal sliding-window pass
        for y in 0..height {
            let row = y * width;
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for k in -r..=r {
                let sx = k.clamp(0, max_x) as usize;
                let idx = (row + sx) * 3;
                sr += u32::from(cur[idx]);
                sg += u32::from(cur[idx + 1]);
                sb += u32::from(cur[idx + 2]);
            }
            for x in 0..width {
                let dst = (row + x) * 3;
                horiz[dst] = (sr / denom) as u8;
                horiz[dst + 1] = (sg / denom) as u8;
                horiz[dst + 2] = (sb / denom) as u8;

                let old_x = (x as isize - r).clamp(0, max_x) as usize;
                let new_x = (x as isize + r + 1).clamp(0, max_x) as usize;
                let old_i = (row + old_x) * 3;
                let new_i = (row + new_x) * 3;
                sr = sr + u32::from(cur[new_i]) - u32::from(cur[old_i]);
                sg = sg + u32::from(cur[new_i + 1]) - u32::from(cur[old_i + 1]);
                sb = sb + u32::from(cur[new_i + 2]) - u32::from(cur[old_i + 2]);
            }
        }

        // Vertical sliding-window pass
        for x in 0..width {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for k in -r..=r {
                let sy = k.clamp(0, max_y) as usize;
                let idx = (sy * width + x) * 3;
                sr += u32::from(horiz[idx]);
                sg += u32::from(horiz[idx + 1]);
                sb += u32::from(horiz[idx + 2]);
            }
            for y in 0..height {
                let dst = (y * width + x) * 3;
                next[dst] = (sr / denom) as u8;
                next[dst + 1] = (sg / denom) as u8;
                next[dst + 2] = (sb / denom) as u8;

                let old_y = (y as isize - r).clamp(0, max_y) as usize;
                let new_y = (y as isize + r + 1).clamp(0, max_y) as usize;
                let old_i = (old_y * width + x) * 3;
                let new_i = (new_y * width + x) * 3;
                sr = sr + u32::from(horiz[new_i]) - u32::from(horiz[old_i]);
                sg = sg + u32::from(horiz[new_i + 1]) - u32::from(horiz[old_i + 1]);
                sb = sb + u32::from(horiz[new_i + 2]) - u32::from(horiz[old_i + 2]);
            }
        }

        std::mem::swap(&mut cur, &mut next);
    }

    cur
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
    use crate::wayland::layer_shell::LayerPlane;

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

    #[test]
    fn layer_shell_src_over_alpha_blending_and_cursor_bounds_clamping() {
        let mut swap = DumbBufferSwapchain::new(64, 48, 64);
        {
            let mut canvas = swap.back_canvas();
            // Pure blue wallpaper backdrop: RGB = (0, 0, 200)
            canvas.clear_rgb(0, 0, 200);

            // 16x8 layer-shell surface with 50% alpha pure red (255, 0, 0, 128)
            let mut layer_rgba = Vec::with_capacity(16 * 8 * 4);
            for _ in 0..(16 * 8) {
                layer_rgba.extend_from_slice(&[255, 0, 0, 128]);
            }
            let buf = ShmPixelBuffer::new(16, 8, layer_rgba).unwrap();

            let snap = DesktopOverlaySnapshot {
                output_width: 64,
                output_height: 48,
                active_workspace: 1,
                occupied_workspaces_mask: 0b10,
                layout_name: "BSP".into(),
                focused_title: String::new(),
                clock_hhmm: "12:00".into(),
                cpu_pct: 12.0,
                mem_pct: 34.0,
                xkb_label: "CH-FR".into(),
                glass_tint: [0.07, 0.08, 0.11, 0.66],
                glass_rim: [1.0, 1.0, 1.0, 0.22],
                accent_rgb: [208, 188, 255],
                corner_radius: 12.0,
                dark_mode: true,
                seed_hex: "#E8A2B8".into(),
                active_wallpaper: furryties_theme::DEFAULT_WALLPAPER_PATH.into(),
                windows: Vec::new(),
                layer_surfaces: vec![OverlayLayerSurface {
                    id: 1,
                    namespace: "furryties-topbar".into(),
                    plane: LayerPlane::Top,
                    rect: Rect::new(4.0, 4.0, 16.0, 8.0),
                    opacity: 1.0,
                    buffer: Some(buf),
                }],
                launcher_open: false,
                launcher_app: None,
                control_center_open: false,
                ai_drawer_open: false,
                overview_open: false,
                power_menu_open: false,
                power_app: None,
                clipboard_open: false,
                calendar_open: false,
                locked: false,
                cursor_x: 5000.0, // intentionally far out-of-bounds
                cursor_y: -42.0,  // intentionally negative
                cursor_visible: true,
                toast_message: None,
            };

            composite_desktop_overlay(&mut canvas, &snap);

            // Inside layer surface: SRC_OVER blended red (~128) + blue (~100)
            let blended = canvas.get_rgb(10, 7).unwrap();
            assert!((120..=136).contains(&blended[0]), "expected red ~128, got {blended:?}");
            assert!((92..=108).contains(&blended[2]), "expected blue ~100, got {blended:?}");

            // Outside layer surface: untouched blue backdrop (0, 0, 200)
            assert_eq!(canvas.get_rgb(30, 30).unwrap(), [0, 0, 200]);

            // Verify software cursor bounds clamping
            assert_eq!(clamp_cursor_pos(-25.0, -10.0, 64, 48), (0, 0));
            assert_eq!(clamp_cursor_pos(999.0, 999.0, 64, 48), (63, 47));
            assert_eq!(clamp_cursor_pos(f32::NAN, f32::INFINITY, 64, 48), (0, 0));
            let clamped = canvas.draw_software_cursor(63.0, 47.0);
            assert_eq!(clamped, (63, 47));
            assert_eq!(canvas.get_rgb(63, 47).unwrap(), [16, 18, 24]);
        }
    }

    #[test]
    fn fallback_liquid_glass_shell_renders_over_wallpaper_and_handles_clicks() {
        let mut swap = DumbBufferSwapchain::new(800, 600, 64);
        let snap = DesktopOverlaySnapshot {
            output_width: 800,
            output_height: 600,
            active_workspace: 1,
            occupied_workspaces_mask: 0b10,
            layout_name: "BSP".into(),
            focused_title: "Furryties Terminal".into(),
            clock_hhmm: "14:30".into(),
            cpu_pct: 22.0,
            mem_pct: 41.0,
            xkb_label: "CH-FR".into(),
            glass_tint: [0.07, 0.08, 0.11, 0.66],
            glass_rim: [1.0, 1.0, 1.0, 0.22],
            accent_rgb: [208, 188, 255],
            corner_radius: 14.0,
            dark_mode: true,
            seed_hex: "#E8A2B8".into(),
            active_wallpaper: furryties_theme::DEFAULT_WALLPAPER_PATH.into(),
            windows: vec![OverlayWindow {
                id: 1,
                app_id: "furryties-term".into(),
                title: "Furryties Terminal".into(),
                rect: Rect::new(40.0, 60.0, 720.0, 440.0),
                focused: true,
                floating: false,
                fullscreen: false,
                opacity: 1.0,
                buffer: None,
                app: None,
            }],
            layer_surfaces: Vec::new(),
            launcher_open: false,
            launcher_app: None,
            control_center_open: false,
            ai_drawer_open: false,
            overview_open: false,
            power_menu_open: false,
            power_app: None,
            clipboard_open: false,
            calendar_open: false,
            locked: false,
            cursor_x: 400.0,
            cursor_y: 300.0,
            cursor_visible: true,
            toast_message: None,
        };

        {
            let mut canvas = swap.back_canvas();
            canvas.clear_rgb(20, 180, 90);
            composite_desktop_overlay(&mut canvas, &snap);
            // TopBar area at (200, 20) should be darkened/blended by Liquid Glass TopBar
            let topbar_px = canvas.get_rgb(200, 20).unwrap();
            assert_ne!(topbar_px, [20, 180, 90], "expected fallback TopBar over wallpaper");
            // Dock area at (400, 560) should be blended by Liquid Glass Dock
            let dock_px = canvas.get_rgb(400, 560).unwrap();
            assert_ne!(dock_px, [20, 180, 90], "expected fallback Dock over wallpaper");
        }

        // Clicking workspace 2 pill on TopBar switches workspace
        assert_eq!(
            hit_test_shell_click(12.0 + 116.0 + 24.0 + 10.0, 20.0, &snap),
            Some(ShellClickAction::SwitchWorkspace(2))
        );
        // Clicking inside window focuses it
        assert_eq!(
            hit_test_shell_click(200.0, 200.0, &snap),
            Some(ShellClickAction::FocusWindow(1))
        );
    }

    #[test]
    fn liquid_glass_blitter_applies_backdrop_blur_and_directional_specular_rim() {
        let mut swap = DumbBufferSwapchain::new(120, 80, 16);
        let mut canvas = swap.back_canvas();
        // Paint left half bright magenta, right half deep navy to create a sharp vertical edge
        canvas.clear_rgb(10, 14, 30);
        canvas.fill_rect_alpha(Rect::new(0.0, 0.0, 60.0, 80.0), [0.95, 0.30, 0.65, 1.0]);

        canvas.blend_rounded_glass_rect(
            Rect::new(10.0, 10.0, 100.0, 60.0),
            12.0,
            [0.08, 0.09, 0.14, 0.28],
            [1.0, 1.0, 1.0, 0.28],
        );

        // Immediately right of the sharp split (x=62), blurred magenta must bleed across the boundary
        let across_edge = canvas.get_rgb(62, 40).unwrap();
        assert!(
            across_edge[0] > 40,
            "backdrop blur must bleed warm luminance across sharp wallpaper edges, got {:?}",
            across_edge
        );
    }
}

