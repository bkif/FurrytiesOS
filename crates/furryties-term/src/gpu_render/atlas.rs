//! Shelf-packed terminal glyph UV atlas supporting regular, bold, italic, and
//! bold-italic face keys with automatic capacity eviction.

use std::collections::HashMap;

/// Cache key identifying a rasterized terminal glyph variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TermGlyphKey {
    pub ch: char,
    pub bold: bool,
    pub italic: bool,
    pub font_px: u16,
}

/// Allocated UV rectangle inside the terminal glyph atlas texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasEntry {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub width_px: u32,
    pub height_px: u32,
    pub last_used_frame: u64,
}

/// Shelf-packing GPU glyph UV cache for `furryties-term`.
#[derive(Debug)]
pub struct TermGlyphAtlas {
    pub width: u32,
    pub height: u32,
    cursor_x: u32,
    cursor_y: u32,
    shelf_height: u32,
    frame_counter: u64,
    pub entries: HashMap<TermGlyphKey, AtlasEntry>,
    pub rebuild_count: u64,
}

impl TermGlyphAtlas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(256),
            height: height.max(256),
            cursor_x: 1,
            cursor_y: 1,
            shelf_height: 0,
            frame_counter: 0,
            entries: HashMap::new(),
            rebuild_count: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame_counter += 1;
    }

    /// Resolves or allocates a glyph slot of `(glyph_w, glyph_h)` pixels in the atlas.
    pub fn get_or_insert(&mut self, key: TermGlyphKey, glyph_w: u32, glyph_h: u32) -> AtlasEntry {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_frame = self.frame_counter;
            return *entry;
        }

        let w = glyph_w.max(1);
        let h = glyph_h.max(1);
        let pad = 1u32;

        if self.cursor_x + w + pad >= self.width {
            self.cursor_x = 1;
            self.cursor_y += self.shelf_height + pad;
            self.shelf_height = 0;
        }

        if self.cursor_y + h + pad >= self.height {
            // Atlas full: reset shelves and track rebuild count.
            self.entries.clear();
            self.cursor_x = 1;
            self.cursor_y = 1;
            self.shelf_height = 0;
            self.rebuild_count += 1;
        }

        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w + pad;
        self.shelf_height = self.shelf_height.max(h);

        let entry = AtlasEntry {
            uv_min: [x as f32 / self.width as f32, y as f32 / self.height as f32],
            uv_max: [
                (x + w) as f32 / self.width as f32,
                (y + h) as f32 / self.height as f32,
            ],
            width_px: w,
            height_px: h,
            last_used_frame: self.frame_counter,
        };
        self.entries.insert(key, entry);
        entry
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for TermGlyphAtlas {
    fn default() -> Self {
        Self::new(1024, 1024)
    }
}
