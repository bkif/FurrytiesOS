//! Pure-Rust archive metadata inspector supporting POSIX ustar TAR archives
//! and ZIP Central Directory headers, including zip-slip path traversal auditing.

use anyhow::{bail, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Detected archive container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Tar,
    Zip,
}

/// Single entry discovered inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    pub is_path_unsafe: bool,
}

/// Summary report produced by inspecting a TAR or ZIP archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSummary {
    pub format: ArchiveFormat,
    pub entries: Vec<ArchiveEntry>,
    pub total_uncompressed: u64,
    pub total_compressed: u64,
    pub unsafe_entry_count: usize,
}

/// Detects archive format from magic bytes / extension and parses its entry table.
pub fn inspect_archive(path: &Path) -> Result<ArchiveSummary> {
    let mut file = File::open(path)?;
    let mut magic = [0u8; 4];
    let n = file.read(&mut magic)?;
    file.seek(SeekFrom::Start(0))?;

    if n >= 4 && &magic == b"PK\x03\x04" || &magic == b"PK\x05\x06" {
        return inspect_zip(&mut file);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    if ext.as_deref() == Some("zip") {
        return inspect_zip(&mut file);
    }
    inspect_tar(&mut file)
}

/// Inspects a POSIX ustar TAR archive from `reader`.
pub fn inspect_tar<R: Read + Seek>(reader: &mut R) -> Result<ArchiveSummary> {
    let mut entries = Vec::new();
    let mut header = [0u8; 512];
    let mut total_uncompressed = 0u64;
    let mut unsafe_entry_count = 0usize;

    loop {
        let mut read_total = 0;
        while read_total < 512 {
            let n = reader.read(&mut header[read_total..])?;
            if n == 0 {
                break;
            }
            read_total += n;
        }
        if read_total < 512 || header.iter().all(|&b| b == 0) {
            break;
        }

        let name_raw = read_cstr(&header[0..100]);
        let prefix_raw = read_cstr(&header[345..500]);
        let full_path = if prefix_raw.is_empty() {
            name_raw
        } else {
            format!("{prefix_raw}/{name_raw}")
        };
        if full_path.is_empty() {
            break;
        }

        let size_str = read_cstr(&header[124..136]);
        let size = u64::from_str_radix(size_str.trim(), 8).unwrap_or(0);
        let typeflag = header[156];
        let is_dir = typeflag == b'5' || full_path.ends_with('/');
        let is_unsafe = is_zip_slip_path(&full_path);
        if is_unsafe {
            unsafe_entry_count += 1;
        }
        total_uncompressed = total_uncompressed.saturating_add(size);

        entries.push(ArchiveEntry {
            path: full_path,
            is_dir,
            uncompressed_size: size,
            compressed_size: size,
            is_path_unsafe: is_unsafe,
        });

        let padded_blocks = (size + 511) / 512;
        reader.seek(SeekFrom::Current((padded_blocks * 512) as i64))?;
    }

    Ok(ArchiveSummary {
        format: ArchiveFormat::Tar,
        entries,
        total_uncompressed,
        total_compressed: total_uncompressed,
        unsafe_entry_count,
    })
}

/// Inspects a ZIP archive by locating its End-Of-Central-Directory (EOCD) record
/// and reading all Central Directory File Headers (`PK\x01\x02`).
pub fn inspect_zip<R: Read + Seek>(reader: &mut R) -> Result<ArchiveSummary> {
    let file_len = reader.seek(SeekFrom::End(0))?;
    let search_len = file_len.min(65_557) as usize;
    reader.seek(SeekFrom::End(-(search_len as i64)))?;
    let mut tail = vec![0u8; search_len];
    reader.read_exact(&mut tail)?;

    // Scan backwards for EOCD signature `PK\x05\x06` (0x06054b50)
    let eocd_pos = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or_else(|| anyhow::anyhow!("ZIP End-Of-Central-Directory signature not found"))?;
    if eocd_pos + 22 > tail.len() {
        bail!("truncated ZIP EOCD header");
    }

    let entry_count = u16::from_le_bytes([tail[eocd_pos + 10], tail[eocd_pos + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        tail[eocd_pos + 16],
        tail[eocd_pos + 17],
        tail[eocd_pos + 18],
        tail[eocd_pos + 19],
    ]) as u64;

    reader.seek(SeekFrom::Start(cd_offset))?;
    let mut entries = Vec::with_capacity(entry_count.min(4096));
    let mut total_uncompressed = 0u64;
    let mut total_compressed = 0u64;
    let mut unsafe_entry_count = 0usize;

    for _ in 0..entry_count {
        let mut hdr = [0u8; 46];
        if reader.read_exact(&mut hdr).is_err() {
            break;
        }
        if &hdr[0..4] != b"PK\x01\x02" {
            break;
        }
        let comp_size = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]) as u64;
        let uncomp_size = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]) as u64;
        let name_len = u16::from_le_bytes([hdr[28], hdr[29]]) as usize;
        let extra_len = u16::from_le_bytes([hdr[30], hdr[31]]) as usize;
        let comment_len = u16::from_le_bytes([hdr[32], hdr[33]]) as usize;

        let mut name_buf = vec![0u8; name_len];
        reader.read_exact(&mut name_buf)?;
        let path = String::from_utf8_lossy(&name_buf).into_owned();
        if extra_len + comment_len > 0 {
            reader.seek(SeekFrom::Current((extra_len + comment_len) as i64))?;
        }

        let is_dir = path.ends_with('/');
        let is_unsafe = is_zip_slip_path(&path);
        if is_unsafe {
            unsafe_entry_count += 1;
        }
        total_uncompressed = total_uncompressed.saturating_add(uncomp_size);
        total_compressed = total_compressed.saturating_add(comp_size);

        entries.push(ArchiveEntry {
            path,
            is_dir,
            uncompressed_size: uncomp_size,
            compressed_size: comp_size,
            is_path_unsafe: is_unsafe,
        });
    }

    Ok(ArchiveSummary {
        format: ArchiveFormat::Zip,
        entries,
        total_uncompressed,
        total_compressed,
        unsafe_entry_count,
    })
}

/// Checks whether an archive member path attempts absolute-path or `..` traversal (Zip-Slip).
pub fn is_zip_slip_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with('\\') {
        return true;
    }
    path.split(['/', '\\']).any(|seg| seg == "..")
}

fn read_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}
