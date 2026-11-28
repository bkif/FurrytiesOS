//! Fast header-only image dimension & color-space inspector for PNG, JPEG,
//! GIF, BMP, and WebP without decoding full pixel buffers.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Extracted image header metadata for the file manager preview panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageMetadata {
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    pub bit_depth: Option<u8>,
    pub color_mode: &'static str,
    pub file_size_bytes: u64,
}

impl ImageMetadata {
    pub fn megapixels(&self) -> f64 {
        (self.width as f64 * self.height as f64) / 1_000_000.0
    }
}

/// Inspects image header bytes from `path` (falling back to `image::image_dimensions`).
pub fn inspect_image_metadata(path: &Path) -> Option<ImageMetadata> {
    let meta = std::fs::metadata(path).ok()?;
    let file_size_bytes = meta.len();
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 64];
    let n = f.read(&mut buf).ok()?;
    let header = &buf[..n];

    if let Some(m) = parse_png_header(header, file_size_bytes) {
        return Some(m);
    }
    if let Some(m) = parse_gif_header(header, file_size_bytes) {
        return Some(m);
    }
    if let Some(m) = parse_bmp_header(header, file_size_bytes) {
        return Some(m);
    }

    // Fallback to `image` crate header reader (covers JPEG SOF0/SOF2 cleanly).
    let (w, h) = image::image_dimensions(path).ok()?;
    let format = if header.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "JPEG"
    } else if header.starts_with(b"\x89PNG") {
        "PNG"
    } else {
        "Image"
    };
    Some(ImageMetadata {
        format,
        width: w,
        height: h,
        bit_depth: None,
        color_mode: "RGB/RGBA",
        file_size_bytes,
    })
}

fn parse_png_header(b: &[u8], file_size_bytes: u64) -> Option<ImageMetadata> {
    if b.len() < 26 || &b[0..8] != b"\x89PNG\r\n\x1a\n" || &b[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
    let height = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
    let bit_depth = Some(b[24]);
    let color_mode = match b[25] {
        0 => "Grayscale",
        2 => "RGB",
        3 => "Indexed",
        4 => "Grayscale+Alpha",
        6 => "RGBA",
        _ => "Unknown",
    };
    Some(ImageMetadata {
        format: "PNG",
        width,
        height,
        bit_depth,
        color_mode,
        file_size_bytes,
    })
}

fn parse_gif_header(b: &[u8], file_size_bytes: u64) -> Option<ImageMetadata> {
    if b.len() < 10 || (&b[0..6] != b"GIF87a" && &b[0..6] != b"GIF89a") {
        return None;
    }
    let width = u16::from_le_bytes([b[6], b[7]]) as u32;
    let height = u16::from_le_bytes([b[8], b[9]]) as u32;
    Some(ImageMetadata {
        format: "GIF",
        width,
        height,
        bit_depth: Some(8),
        color_mode: "Indexed",
        file_size_bytes,
    })
}

fn parse_bmp_header(b: &[u8], file_size_bytes: u64) -> Option<ImageMetadata> {
    if b.len() < 30 || &b[0..2] != b"BM" {
        return None;
    }
    let width = i32::from_le_bytes([b[18], b[19], b[20], b[21]]).unsigned_abs();
    let height = i32::from_le_bytes([b[22], b[23], b[24], b[25]]).unsigned_abs();
    let bpp = u16::from_le_bytes([b[28], b[29]]);
    Some(ImageMetadata {
        format: "BMP",
        width,
        height,
        bit_depth: Some((bpp.min(32)) as u8),
        color_mode: if bpp == 32 { "BGRA" } else { "BGR" },
        file_size_bytes,
    })
}
