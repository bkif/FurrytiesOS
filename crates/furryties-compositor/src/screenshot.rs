//! Native framebuffer screenshot capture & PNG exporter for `furryties-compositor`.
//!
//! Supports full-output, focused-window, and interactive drag-region capture from
//! RGBA8888 or little-endian XRGB8888 scanout buffers with arbitrary row stride,
//! clamping crop bounds safely and encoding lossless PNGs to `~/Pictures/Screenshots/`.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use furryties_ui::math::{Rect, Vec2};
use image::{ImageFormat, RgbaImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Supported source pixel layouts for compositor framebuffer capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 4 bytes per pixel: `[R, G, B, A]`.
    Rgba8888,
    /// 4 bytes per pixel little-endian DRM XRGB8888 (`[B, G, R, X]` in memory).
    Xrgb8888,
}

/// Borrowed view into a 2D compositor framebuffer with explicit byte stride.
#[derive(Debug, Clone, Copy)]
pub struct FramebufferView<'a> {
    pub width: u32,
    pub height: u32,
    pub stride_bytes: usize,
    pub format: PixelFormat,
    pub pixels: &'a [u8],
}

impl<'a> FramebufferView<'a> {
    /// Validates geometry, stride, and buffer capacity before pixel reads.
    pub fn validate(&self) -> Result<()> {
        if self.width == 0 || self.height == 0 {
            anyhow::bail!("cannot capture empty framebuffer ({}x{})", self.width, self.height);
        }
        let min_stride = (self.width as usize)
            .checked_mul(4)
            .ok_or_else(|| anyhow::anyhow!("framebuffer width overflow"))?;
        if self.stride_bytes < min_stride {
            anyhow::bail!(
                "framebuffer stride {} is smaller than minimum row size {}",
                self.stride_bytes,
                min_stride
            );
        }
        let required = self
            .stride_bytes
            .checked_mul(self.height as usize)
            .ok_or_else(|| anyhow::anyhow!("framebuffer byte length overflow"))?;
        if self.pixels.len() < required {
            anyhow::bail!(
                "framebuffer slice truncated: got {} bytes, need at least {}",
                self.pixels.len(),
                required
            );
        }
        Ok(())
    }
}

/// Screenshot capture mode requested by keybind or IPC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CaptureMode {
    FullOutput,
    ActiveWindow(Rect),
    Region(Rect),
}

/// Stateful pointer drag selector for interactive screen-region capture (`Super+Print`).
#[derive(Debug, Clone, Default)]
pub struct CaptureRegionSelector {
    pub active: bool,
    pub anchor: Option<Vec2>,
    pub current: Option<Vec2>,
}

impl CaptureRegionSelector {
    pub fn begin(&mut self, start: Vec2) {
        self.active = true;
        self.anchor = Some(start);
        self.current = Some(start);
    }

    pub fn update(&mut self, pos: Vec2) {
        if self.active {
            self.current = Some(pos);
        }
    }

    /// Returns the normalized positive-dimension selection rectangle clamped to `bounds`.
    pub fn normalized_rect(&self, bounds: Rect) -> Option<Rect> {
        let a = self.anchor?;
        let b = self.current?;
        let x0 = a.x.min(b.x).clamp(bounds.x, bounds.x + bounds.width);
        let y0 = a.y.min(b.y).clamp(bounds.y, bounds.y + bounds.height);
        let x1 = a.x.max(b.x).clamp(bounds.x, bounds.x + bounds.width);
        let y1 = a.y.max(b.y).clamp(bounds.y, bounds.y + bounds.height);
        let w = (x1 - x0).max(0.0);
        let h = (y1 - y0).max(0.0);
        if w < 1.0 || h < 1.0 {
            return None;
        }
        Some(Rect::new(x0, y0, w, h))
    }

    /// Completes the drag and returns the finalized clamped region if non-empty.
    pub fn finish(&mut self, bounds: Rect) -> Option<Rect> {
        let rect = self.normalized_rect(bounds);
        self.active = false;
        self.anchor = None;
        self.current = None;
        rect
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.anchor = None;
        self.current = None;
    }
}

/// Metadata describing a completed screenshot write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotArtifact {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub png_bytes: usize,
}

/// Resolves the default user screenshot output directory (`~/Pictures/Screenshots`).
pub fn default_screenshots_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Pictures").join("Screenshots")
}

/// Formats a collision-resistant UTC timestamped screenshot filename.
pub fn format_screenshot_filename(prefix: &str, when: DateTime<Utc>) -> String {
    let clean_prefix: String = prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let tag = if clean_prefix.is_empty() {
        "furryties"
    } else {
        clean_prefix.as_str()
    };
    format!("{tag}-{}.png", when.format("%Y%m%d-%H%M%S-%3f"))
}

/// Crops `fb` according to `mode`, converting little-endian `XRGB8888` rows to packed `RGBA8888`.
pub fn crop_framebuffer_to_rgba(
    fb: &FramebufferView<'_>,
    mode: CaptureMode,
) -> Result<(u32, u32, Vec<u8>)> {
    fb.validate()?;

    let (x0, y0, cw, ch) = match mode {
        CaptureMode::FullOutput => (0u32, 0u32, fb.width, fb.height),
        CaptureMode::ActiveWindow(rect) | CaptureMode::Region(rect) => {
            clamp_rect_to_dimensions(rect, fb.width, fb.height)?
        }
    };

    let mut out = Vec::with_capacity((cw as usize) * (ch as usize) * 4);
    for row in 0..ch {
        let src_y = (y0 + row) as usize;
        let row_offset = src_y * fb.stride_bytes + (x0 as usize) * 4;
        let row_slice = &fb.pixels[row_offset..row_offset + (cw as usize) * 4];
        match fb.format {
            PixelFormat::Rgba8888 => out.extend_from_slice(row_slice),
            PixelFormat::Xrgb8888 => {
                for px in row_slice.chunks_exact(4) {
                    out.push(px[2]);
                    out.push(px[1]);
                    out.push(px[0]);
                    out.push(255);
                }
            }
        }
    }

    Ok((cw, ch, out))
}

fn clamp_rect_to_dimensions(rect: Rect, width: u32, height: u32) -> Result<(u32, u32, u32, u32)> {
    let max_x = width as f32;
    let max_y = height as f32;
    let x0 = rect.x.floor().clamp(0.0, max_x) as u32;
    let y0 = rect.y.floor().clamp(0.0, max_y) as u32;
    let x1 = (rect.x + rect.width).ceil().clamp(0.0, max_x) as u32;
    let y1 = (rect.y + rect.height).ceil().clamp(0.0, max_y) as u32;
    if x1 <= x0 || y1 <= y0 {
        anyhow::bail!("capture crop rectangle lies outside framebuffer bounds");
    }
    Ok((x0, y0, x1 - x0, y1 - y0))
}

/// Encodes packed `RGBA8888` pixel data into an in-memory PNG byte vector.
pub fn encode_rgba_png(width: u32, height: u32, rgba: Vec<u8>) -> Result<Vec<u8>> {
    let img = RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| anyhow::anyhow!("invalid RGBA buffer length for {width}x{height}"))?;
    let mut cursor = Cursor::new(Vec::new());
    img.write_to(&mut cursor, ImageFormat::Png)
        .context("failed to encode screenshot PNG")?;
    Ok(cursor.into_inner())
}

/// Captures `fb` under `mode` and writes the resulting PNG atomically into `output_dir`.
pub fn capture_and_save_png(
    fb: &FramebufferView<'_>,
    mode: CaptureMode,
    output_dir: &Path,
    prefix: &str,
) -> Result<ScreenshotArtifact> {
    let (w, h, rgba) = crop_framebuffer_to_rgba(fb, mode)?;
    let png = encode_rgba_png(w, h, rgba)?;
    std::fs::create_dir_all(output_dir)
        .with_context(|| format!("failed to create screenshot directory {}", output_dir.display()))?;

    let filename = format_screenshot_filename(prefix, Utc::now());
    let final_path = output_dir.join(&filename);
    let tmp_path = output_dir.join(format!(".{filename}.tmp"));

    std::fs::write(&tmp_path, &png)
        .with_context(|| format!("failed to write temporary screenshot {}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, &final_path).with_context(|| {
        format!(
            "failed to finalize screenshot {} -> {}",
            tmp_path.display(),
            final_path.display()
        )
    })?;

    Ok(ScreenshotArtifact {
        path: final_path,
        width: w,
        height: h,
        png_bytes: png.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_handles_xrgb8888_padded_stride_and_bounds_clamping() {
        let width = 4u32;
        let height = 3u32;
        let stride_bytes = 24usize;
        let mut buf = vec![0u8; stride_bytes * height as usize];

        for y in 0..height {
            for x in 0..width {
                let off = y as usize * stride_bytes + x as usize * 4;
                buf[off] = (x * 40) as u8;
                buf[off + 1] = (y * 60) as u8;
                buf[off + 2] = 200;
                buf[off + 3] = 0;
            }
        }

        let fb = FramebufferView {
            width,
            height,
            stride_bytes,
            format: PixelFormat::Xrgb8888,
            pixels: &buf,
        };

        let (cw, ch, rgba) =
            crop_framebuffer_to_rgba(&fb, CaptureMode::Region(Rect::new(1.0, 1.0, 10.0, 2.0)))
                .unwrap();
        assert_eq!((cw, ch), (3, 2));
        assert_eq!(&rgba[0..4], &[200, 60, 40, 255]);
    }

    #[test]
    fn region_selector_normalizes_reverse_drag_and_clamps() {
        let mut sel = CaptureRegionSelector::default();
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        sel.begin(Vec2::new(400.0, 300.0));
        sel.update(Vec2::new(-50.0, 120.0));
        let rect = sel.finish(screen).unwrap();
        assert_eq!(rect, Rect::new(0.0, 120.0, 400.0, 180.0));
        assert!(!sel.active);
    }

    #[test]
    fn capture_and_save_writes_valid_png_file() {
        let w = 8u32;
        let h = 6u32;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[24, 140, 220, 255]);
        }
        let fb = FramebufferView {
            width: w,
            height: h,
            stride_bytes: (w * 4) as usize,
            format: PixelFormat::Rgba8888,
            pixels: &rgba,
        };

        let dir = std::env::temp_dir().join(format!(
            "furryties-screenshot-test-{}",
            std::process::id()
        ));
        let artifact = capture_and_save_png(&fb, CaptureMode::FullOutput, &dir, "unit").unwrap();
        assert_eq!((artifact.width, artifact.height), (8, 6));
        assert!(artifact.png_bytes > 24);
        assert!(artifact.path.is_file());

        let decoded = image::open(&artifact.path).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (8, 6));
        assert_eq!(decoded.get_pixel(0, 0).0, [24, 140, 220, 255]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
