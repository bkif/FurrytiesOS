//! Pacman `/var/cache/pacman/pkg` archive filename parser and paccache-style
//! retention / disk reclamation planner.

use crate::alpm::vercmp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Parsed metadata for a cached `.pkg.tar.*` archive in `/var/cache/pacman/pkg`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedArchive {
    pub path: PathBuf,
    pub filename: String,
    pub name: String,
    pub version: String,
    pub arch: String,
    pub compression: String,
    pub size_bytes: u64,
}

/// Result of planning a cache cleanup pass (`paccache -rk <keep_versions>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheCleanPlan {
    pub total_archives: usize,
    pub total_bytes: u64,
    pub keep_archives: Vec<CachedArchive>,
    pub remove_archives: Vec<CachedArchive>,
    pub reclaimable_bytes: u64,
}

/// Parses an Arch Linux package archive filename like
/// `linux-zen-6.11.5.zen1-1-x86_64.pkg.tar.zst` or `mesa-1:24.2.5-1-x86_64.pkg.tar.xz`.
pub fn parse_pkg_archive_filename(filename: &str, path: PathBuf, size_bytes: u64) -> Option<CachedArchive> {
    // Ignore detached GPG signatures
    if filename.ends_with(".sig") {
        return None;
    }
    let marker = ".pkg.tar.";
    let idx = filename.rfind(marker)?;
    let stem = &filename[..idx];
    let compression = filename[idx + marker.len()..].to_string();
    if compression.is_empty() {
        return None;
    }

    // Format: <pkgname>-<pkgver>-<pkgrel>-<arch>
    let mut parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() < 4 {
        return None;
    }
    // rsplitn(4, '-') yields [arch, pkgrel, pkgver, pkgname]
    let arch = parts.remove(0).to_string();
    let pkgrel = parts.remove(0);
    let pkgver = parts.remove(0);
    let name = parts.remove(0).to_string();
    if name.is_empty() || pkgver.is_empty() || pkgrel.is_empty() || arch.is_empty() {
        return None;
    }
    let version = format!("{pkgver}-{pkgrel}");

    Some(CachedArchive {
        path,
        filename: filename.to_string(),
        name,
        version,
        arch,
        compression,
        size_bytes,
    })
}

/// Scans a pacman cache directory on disk and parses all `.pkg.tar.*` archives.
pub fn scan_cache_dir(dir: &Path) -> Vec<CachedArchive> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if let Some(parsed) = parse_pkg_archive_filename(fname, path.clone(), size) {
            out.push(parsed);
        }
    }
    out
}

/// Plans cache eviction using exact ALPM version ordering (`vercmp`).
///
/// - For packages present in `installed_names`, retains the newest `keep_installed` versions.
/// - For uninstalled packages, retains the newest `keep_uninstalled` versions (typically `0` or `1`).
pub fn plan_cache_cleanup(
    archives: &[CachedArchive],
    installed_names: &BTreeSet<String>,
    keep_installed: usize,
    keep_uninstalled: usize,
) -> CacheCleanPlan {
    let mut grouped: BTreeMap<String, Vec<CachedArchive>> = BTreeMap::new();
    let mut total_bytes = 0u64;

    for arc in archives {
        total_bytes = total_bytes.saturating_add(arc.size_bytes);
        grouped.entry(arc.name.clone()).or_default().push(arc.clone());
    }

    let mut keep_archives = Vec::new();
    let mut remove_archives = Vec::new();
    let mut reclaimable_bytes = 0u64;

    for (pkg_name, mut versions) in grouped {
        // Sort newest version first via ALPM vercmp
        versions.sort_by(|a, b| {
            vercmp(&b.version, &a.version)
                .then_with(|| b.filename.cmp(&a.filename))
        });

        let keep_limit = if installed_names.contains(&pkg_name) {
            keep_installed
        } else {
            keep_uninstalled
        };

        for (idx, item) in versions.into_iter().enumerate() {
            if idx < keep_limit {
                keep_archives.push(item);
            } else {
                reclaimable_bytes = reclaimable_bytes.saturating_add(item.size_bytes);
                remove_archives.push(item);
            }
        }
    }

    CacheCleanPlan {
        total_archives: archives.len(),
        total_bytes,
        keep_archives,
        remove_archives,
        reclaimable_bytes,
    }
}
