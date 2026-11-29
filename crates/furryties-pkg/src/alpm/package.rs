//! Strongly-typed ALPM package metadata and IPC conversion helpers.

use furryties_ipc::app_types::{PackageRecord, PackageSource};
use serde::{Deserialize, Serialize};

/// Why a package is installed in the local pacman DB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InstallReason {
    #[default]
    Explicit,
    Dependency,
}

/// Complete Arch Linux ALPM package descriptor parsed from `desc`/`depends`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AlpmPackage {
    pub name: String,
    pub base: Option<String>,
    pub version: String,
    pub description: String,
    pub url: Option<String>,
    pub arch: String,
    pub repo: String,
    pub source: PackageSource,
    pub installed: bool,
    pub reason: InstallReason,
    pub compressed_size: u64,
    pub installed_size: u64,
    pub install_date_epoch: Option<i64>,
    pub packager: Option<String>,
    pub sha256sum: Option<String>,
    pub groups: Vec<String>,
    pub licenses: Vec<String>,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub conflicts: Vec<String>,
    pub provides: Vec<String>,
    pub replaces: Vec<String>,
}

impl AlpmPackage {
    /// Converts into the compact IPC [`PackageRecord`] sent over `furrytiesd`.
    pub fn to_ipc_record(&self, available_version: Option<String>) -> PackageRecord {
        PackageRecord {
            name: self.name.clone(),
            version: self.version.clone(),
            available_version,
            description: self.description.clone(),
            source: self.source,
            installed: self.installed,
            installed_size_bytes: self.installed_size,
            depends: self.depends.clone(),
            groups: self.groups.clone(),
        }
    }
}

/// Detected available upgrade comparing local installed version vs sync repository version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCandidate {
    pub name: String,
    pub repo: String,
    pub old_version: String,
    pub new_version: String,
    pub download_bytes: u64,
    pub net_size_delta_bytes: i64,
}

/// Human-friendly IEC byte formatting (e.g., `12.4 MiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}
