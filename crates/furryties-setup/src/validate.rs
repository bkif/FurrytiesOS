//! Pre-flight installation configuration validator catching invalid disks,
//! hostnames, usernames, weak LUKS2 passphrases, and BIOS/UEFI mismatches.

use crate::disk::BlockDevice;
use crate::install::InstallConfig;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Minimum recommended disk capacity in GiB for FurrytiesOS + Btrfs snapshots.
pub const MIN_DISK_GIB: f64 = 20.0;

/// Structured pre-flight validation result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Validates `cfg` against discovered `disks` and host environment checks.
pub fn validate_install_config(cfg: &InstallConfig, disks: &[BlockDevice]) -> ValidationReport {
    let mut report = ValidationReport::default();

    // 1. Target disk path & size checks
    if !cfg.target_disk.starts_with("/dev/") || cfg.target_disk.len() < 7 {
        report.errors.push(format!(
            "Invalid target disk '{}': expected a /dev/* block device path.",
            cfg.target_disk
        ));
    }
    if cfg.target_disk.contains(' ') || cfg.target_disk.contains(';') || cfg.target_disk.contains('|') {
        report
            .errors
            .push("Target disk path contains illegal shell metacharacters.".into());
    }

    if let Some(dev) = disks.iter().find(|d| d.dev_path() == cfg.target_disk) {
        if let Some(gib) = dev.size_gib() {
            if gib < MIN_DISK_GIB {
                report.errors.push(format!(
                    "Target disk {} is only {:.1} GiB (minimum required: {:.0} GiB).",
                    cfg.target_disk, gib, MIN_DISK_GIB
                ));
            }
        }
        if dev.is_removable() {
            report.warnings.push(format!(
                "Target disk {} appears to be removable/USB media.",
                cfg.target_disk
            ));
        }
        if let Some(ref mp) = dev.mountpoint {
            if !mp.is_empty() {
                report.errors.push(format!(
                    "Target disk {} is currently mounted at '{}'; unmount before installing.",
                    cfg.target_disk, mp
                ));
            }
        }
    }

    // 2. Hostname (RFC 1123)
    let host_re = Regex::new(r"^[a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?$").unwrap();
    if !host_re.is_match(&cfg.hostname) {
        report.errors.push(format!(
            "Invalid hostname '{}': must match RFC 1123 alphanumeric/hyphen rules.",
            cfg.hostname
        ));
    }

    // 3. POSIX username
    let user_re = Regex::new(r"^[a-z_][a-z0-9_-]{0,31}$").unwrap();
    if !user_re.is_match(&cfg.username) {
        report.errors.push(format!(
            "Invalid username '{}': must be lowercase POSIX identifier.",
            cfg.username
        ));
    }
    if matches!(cfg.username.as_str(), "root" | "daemon" | "bin" | "nobody") {
        report.errors.push(format!(
            "Reserved system account '{}' cannot be used as the primary user.",
            cfg.username
        ));
    }

    // 4. Locale & timezone sanity
    if !cfg.locale.ends_with(".UTF-8") {
        report.warnings.push(format!(
            "Locale '{}' is not UTF-8; Wayland & Furryties apps expect UTF-8.",
            cfg.locale
        ));
    }
    if !cfg.timezone.contains('/') && cfg.timezone != "UTC" {
        report.errors.push(format!(
            "Invalid timezone '{}': expected Region/City or UTC.",
            cfg.timezone
        ));
    }

    // 5. LUKS2 passphrase check when encryption enabled
    if cfg.enable_luks2 {
        if let Some(ref pass) = cfg.luks_passphrase_hint {
            if pass.len() < 10 {
                report.errors.push(
                    "LUKS2 encryption passphrase must be at least 10 characters long.".into(),
                );
            }
        } else {
            report.warnings.push(
                "LUKS2 encryption enabled: interactive passphrase prompt will run during formatting.".into(),
            );
        }
    }

    // 6. EFI firmware check
    if !Path::new("/sys/firmware/efi").exists() {
        report.warnings.push(
            "Host is not booted in UEFI mode (/sys/firmware/efi absent); UEFI bootloader requires UEFI firmware.".into(),
        );
    }

    report
}
