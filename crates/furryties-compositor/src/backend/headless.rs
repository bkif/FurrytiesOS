//! Headless virtual output backend with software RGBA8 framebuffer for
//! CI testing, offscreen screencopy verification, and remote virtual displays.

use crate::backend::OutputInfo;
use furryties_ui::math::{ColorRGBA, Rect};

/// Headless virtual display storing an in-memory RGBA8 framebuffer.
#[derive(Debug, Clone)]
pub struct HeadlessBackend {
    pub output: OutputInfo,
    pub framebuffer: Vec<u8>,
    pub frames_presented: u64,
}

impl HeadlessBackend {
    pub fn new(name: impl Into<String>, width: u32, height: u32, refresh_mhz: u32) -> Self {
        let w = width.clamp(64, 7680);
        let h = height.clamp(64, 4320);
        Self {
            output: OutputInfo {
                name: name.into(),
                width: w,
                height: h,
                refresh_mhz: refresh_mhz.max(24_000),
                scale: 1.0,
            },
            framebuffer: vec![0u8; (w as usize) * (h as usize) * 4],
            frames_presented: 0,
        }
    }

    pub fn clear(&mut self, color: ColorRGBA) {
        let px = [
            (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
        for chunk in self.framebuffer.chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
    }

    /// Alpha-blends a solid rectangle directly into the software framebuffer.
    pub fn fill_rect(&mut self, rect: Rect, color: ColorRGBA) {
        let w = self.output.width as i32;
        let h = self.output.height as i32;
        let x0 = (rect.x.floor() as i32).clamp(0, w);
        let y0 = (rect.y.floor() as i32).clamp(0, h);
        let x1 = ((rect.x + rect.width).ceil() as i32).clamp(0, w);
        let y1 = ((rect.y + rect.height).ceil() as i32).clamp(0, h);

        let sa = color.a.clamp(0.0, 1.0);
        let sr = color.r.clamp(0.0, 1.0) * 255.0;
        let sg = color.g.clamp(0.0, 1.0) * 255.0;
        let sb = color.b.clamp(0.0, 1.0) * 255.0;
        let inv_a = 1.0 - sa;

        for y in y0..y1 {
            for x in x0..x1 {
                let idx = ((y as usize) * (self.output.width as usize) + (x as usize)) * 4;
                self.framebuffer[idx] = (sr * sa + self.framebuffer[idx] as f32 * inv_a).round() as u8;
                self.framebuffer[idx + 1] =
                    (sg * sa + self.framebuffer[idx + 1] as f32 * inv_a).round() as u8;
                self.framebuffer[idx + 2] =
                    (sb * sa + self.framebuffer[idx + 2] as f32 * inv_a).round() as u8;
                self.framebuffer[idx + 3] = 255;
            }
        }
    }

    pub fn present(&mut self) -> u64 {
        self.frames_presented += 1;
        self.frames_presented
    }

    pub fn pixel_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.output.width || y >= self.output.height {
            return None;
        }
        let idx = ((y as usize) * (self.output.width as usize) + (x as usize)) * 4;
        Some([
            self.framebuffer[idx],
            self.framebuffer[idx + 1],
            self.framebuffer[idx + 2],
            self.framebuffer[idx + 3],
        ])
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.clamp(64, 7680);
        let h = height.clamp(64, 4320);
        self.output.width = w;
        self.output.height = h;
        self.framebuffer.resize((w as usize) * (h as usize) * 4, 0);
    }
}
