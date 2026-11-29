//! `zwlr_screencopy_manager_v1` & region screenshot capture engine.
//!
//! Supports full-output, rectangular-region, and single-window captures with
//! optional cursor compositing, RGBA8 buffer cropping, and zero-dependency
//! binary PPM (`P6`) serialization for instant screenshot export.

use furryties_ui::math::Rect;
use std::path::Path;

/// Capture scope requested via IPC or `zwlr_screencopy_manager_v1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CaptureScope {
    FullOutput,
    Region(Rect),
    Window(u64),
}

/// Screencopy request descriptor.
#[derive(Debug, Clone)]
pub struct ScreencopyRequest {
    pub id: u64,
    pub output_name: String,
    pub scope: CaptureScope,
    pub overlay_cursor: bool,
    pub wait_for_damage: bool,
}

/// Captured RGBA8 frame buffer ready for SHM delivery or file export.
#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub request_id: u64,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub rgba8: Vec<u8>,
}

impl CapturedFrame {
    /// Crops a rectangular region out of a full-output RGBA8 framebuffer.
    pub fn crop_from_rgba(
        request_id: u64,
        src: &[u8],
        src_w: u32,
        src_h: u32,
        region: Rect,
    ) -> Result<Self, String> {
        let expected = (src_w as usize) * (src_h as usize) * 4;
        if src.len() < expected {
            return Err(format!(
                "source buffer len {} smaller than {}x{}x4",
                src.len(),
                src_w,
                src_h
            ));
        }

        let x0 = (region.x.floor() as i64).clamp(0, src_w as i64) as u32;
        let y0 = (region.y.floor() as i64).clamp(0, src_h as i64) as u32;
        let x1 = ((region.x + region.width).ceil() as i64).clamp(x0 as i64, src_w as i64) as u32;
        let y1 = ((region.y + region.height).ceil() as i64).clamp(y0 as i64, src_h as i64) as u32;

        let cw = x1.saturating_sub(x0).max(1);
        let ch = y1.saturating_sub(y0).max(1);
        let stride = cw * 4;
        let mut rgba8 = vec![0u8; (stride as usize) * (ch as usize)];

        for row in 0..ch {
            let src_y = (y0 + row).min(src_h.saturating_sub(1));
            let src_off = ((src_y as usize) * (src_w as usize) + (x0 as usize)) * 4;
            let dst_off = (row as usize) * (stride as usize);
            let copy_bytes = ((src_w.saturating_sub(x0)).min(cw) as usize) * 4;
            rgba8[dst_off..dst_off + copy_bytes]
                .copy_from_slice(&src[src_off..src_off + copy_bytes]);
        }

        Ok(Self {
            request_id,
            width: cw,
            height: ch,
            stride,
            rgba8,
        })
    }

    /// Encodes the frame as binary PPM (`P6`) bytes for fast lossless inspection/export.
    pub fn to_ppm_bytes(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let mut out = Vec::with_capacity(header.len() + (self.width * self.height * 3) as usize);
        out.extend_from_slice(header.as_bytes());
        for px in self.rgba8.chunks_exact(4) {
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        }
        out
    }

    /// Writes the captured frame as a PPM file to `path`.
    pub fn save_ppm(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_ppm_bytes())
    }
}

/// Queue managing pending `zwlr_screencopy` capture requests.
#[derive(Debug, Default)]
pub struct ScreencopyManager {
    pending: Vec<ScreencopyRequest>,
    next_id: u64,
    completed_count: u64,
}

impl ScreencopyManager {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            next_id: 1,
            completed_count: 0,
        }
    }

    pub fn enqueue(
        &mut self,
        output_name: impl Into<String>,
        scope: CaptureScope,
        overlay_cursor: bool,
        wait_for_damage: bool,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.push(ScreencopyRequest {
            id,
            output_name: output_name.into(),
            scope,
            overlay_cursor,
            wait_for_damage,
        });
        id
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Satisfies all pending requests for `output_name` from the current RGBA8 buffer.
    pub fn fulfill_for_output(
        &mut self,
        output_name: &str,
        src_rgba: &[u8],
        src_w: u32,
        src_h: u32,
        window_lookup: impl Fn(u64) -> Option<Rect>,
    ) -> Vec<CapturedFrame> {
        let mut ready = Vec::new();
        let mut remaining = Vec::new();
        for req in self.pending.drain(..) {
            if req.output_name != output_name {
                remaining.push(req);
                continue;
            }
            let region = match req.scope {
                CaptureScope::FullOutput => Rect::new(0.0, 0.0, src_w as f32, src_h as f32),
                CaptureScope::Region(r) => r,
                CaptureScope::Window(wid) => match window_lookup(wid) {
                    Some(r) => r,
                    None => continue,
                },
            };
            if let Ok(frame) = CapturedFrame::crop_from_rgba(req.id, src_rgba, src_w, src_h, region)
            {
                self.completed_count += 1;
                ready.push(frame);
            }
        }
        self.pending = remaining;
        ready
    }

    pub fn completed_count(&self) -> u64 {
        self.completed_count
    }
}
