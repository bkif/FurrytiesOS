//! `fontdue` glyph rasterizer and dynamic 2D shelf-packed texture atlas.

use crate::{Result, UiError};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;

/// Cache key for a rasterized glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub ch: char,
    pub px_tenths: u16,
}

/// UV coordinates and metrics for a glyph packed into [`GlyphAtlas`].
#[derive(Debug, Clone, Copy)]
pub struct AtlasEntry {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub metrics: Metrics,
}

/// Single-channel (R8) dynamic glyph texture atlas backed by `fontdue`.
pub struct GlyphAtlas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    cursor_x: usize,
    cursor_y: usize,
    row_height: usize,
    entries: HashMap<GlyphKey, AtlasEntry>,
    font: Option<Font>,
    dirty: bool,
}

impl GlyphAtlas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0u8; width * height],
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            entries: HashMap::new(),
            font: None,
            dirty: false,
        }
    }

    /// Loads a TrueType/OpenType font from raw bytes.
    pub fn load_font_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        let font = Font::from_bytes(bytes, FontSettings::default())
            .map_err(|e| UiError::FontLoad(e.to_string()))?;
        self.font = Some(font);
        self.entries.clear();
        self.pixels.fill(0);
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        self.dirty = true;
        Ok(())
    }

    /// Rasterizes `ch` at `px` size if not already cached, returning its [`AtlasEntry`].
    pub fn get_or_rasterize(&mut self, ch: char, px: f32) -> Result<AtlasEntry> {
        let key = GlyphKey {
            ch,
            px_tenths: (px * 10.0).round() as u16,
        };
        if let Some(&entry) = self.entries.get(&key) {
            return Ok(entry);
        }

        let Some(ref font) = self.font else {
            return Err(UiError::FontLoad("no font loaded into GlyphAtlas".into()));
        };

        let (metrics, bitmap) = font.rasterize(ch, px);
        let gw = metrics.width;
        let gh = metrics.height;

        if self.cursor_x + gw + 1 >= self.width {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 1;
            self.row_height = 0;
        }
        if self.cursor_y + gh + 1 >= self.height {
            return Err(UiError::AtlasFull);
        }

        for row in 0..gh {
            let dst_offset = (self.cursor_y + row) * self.width + self.cursor_x;
            let src_offset = row * gw;
            self.pixels[dst_offset..dst_offset + gw]
                .copy_from_slice(&bitmap[src_offset..src_offset + gw]);
        }

        let entry = AtlasEntry {
            uv_min: [
                self.cursor_x as f32 / self.width as f32,
                self.cursor_y as f32 / self.height as f32,
            ],
            uv_max: [
                (self.cursor_x + gw) as f32 / self.width as f32,
                (self.cursor_y + gh) as f32 / self.height as f32,
            ],
            metrics,
        };

        self.cursor_x += gw + 1;
        self.row_height = self.row_height.max(gh);
        self.dirty = true;
        self.entries.insert(key, entry);
        Ok(entry)
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn take_dirty(&mut self) -> bool {
        let d = self.dirty;
        self.dirty = false;
        d
    }
}
