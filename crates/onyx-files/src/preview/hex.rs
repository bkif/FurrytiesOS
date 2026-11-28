//! Binary hex + ASCII dump previewer with magic-byte container signature detection.

/// Formatted hex dump preview for binary files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexPreview {
    pub magic_label: &'static str,
    pub total_bytes: usize,
    pub rows: Vec<String>,
}

/// Identifies common binary formats from leading magic bytes.
pub fn sniff_magic(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x7fELF") {
        "ELF Executable / Shared Object"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "PNG Image"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "JPEG Image"
    } else if bytes.starts_with(b"%PDF-") {
        "PDF Document"
    } else if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        "ZIP Archive"
    } else if bytes.starts_with(&[0x1F, 0x8B]) {
        "GZIP Compressed Stream"
    } else if bytes.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        "Zstandard Compressed Stream"
    } else if bytes.starts_with(b"\x00asm") {
        "WebAssembly Binary"
    } else if bytes.starts_with(b"SQLite format 3\0") {
        "SQLite 3 Database"
    } else {
        "Binary Data"
    }
}

/// Formats up to `max_bytes` of `bytes` into classic 16-byte-per-row hex + ASCII lines.
pub fn format_hex_dump(bytes: &[u8], max_bytes: usize) -> HexPreview {
    let limit = bytes.len().min(max_bytes);
    let mut rows = Vec::with_capacity((limit + 15) / 16);

    for (chunk_idx, chunk) in bytes[..limit].chunks(16).enumerate() {
        let offset = chunk_idx * 16;
        let mut hex_part = String::with_capacity(49);
        let mut ascii_part = String::with_capacity(16);

        for i in 0..16 {
            if i == 8 {
                hex_part.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                hex_part.push_str(&format!("{b:02x} "));
                ascii_part.push(if (0x20..=0x7E).contains(&b) {
                    b as char
                } else {
                    '.'
                });
            } else {
                hex_part.push_str("   ");
            }
        }
        rows.push(format!("{offset:08x}  {hex_part} |{ascii_part}|"));
    }

    HexPreview {
        magic_label: sniff_magic(bytes),
        total_bytes: bytes.len(),
        rows,
    }
}
