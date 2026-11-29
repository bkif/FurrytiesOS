//! Arch Linux `/var/lib/pacman/local/*/desc` and sync repository database parser.

use crate::alpm::package::{AlpmPackage, InstallReason, UpdateCandidate};
use crate::alpm::version::vercmp;
use furryties_ipc::app_types::PackageSource;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Parses a single pacman `desc` (and/or `depends`) text payload into an [`AlpmPackage`].
pub fn parse_desc_text(content: &str, repo: &str, installed: bool) -> Option<AlpmPackage> {
    let mut pkg = AlpmPackage {
        repo: repo.to_string(),
        source: match repo {
            "furryties" => PackageSource::FurrytiesRepo,
            "aur" => PackageSource::Aur,
            _ => PackageSource::OfficialRepo,
        },
        installed,
        reason: InstallReason::Explicit,
        ..Default::default()
    };

    let mut current_section = "";
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('%') && line.ends_with('%') && line.len() > 2 {
            current_section = &line[1..line.len() - 1];
            continue;
        }
        match current_section {
            "NAME" => pkg.name = line.to_string(),
            "BASE" => pkg.base = Some(line.to_string()),
            "VERSION" => pkg.version = line.to_string(),
            "DESC" => pkg.description = line.to_string(),
            "URL" => pkg.url = Some(line.to_string()),
            "ARCH" => pkg.arch = line.to_string(),
            "CSIZE" => pkg.compressed_size = line.parse().unwrap_or(0),
            "SIZE" | "ISIZE" => pkg.installed_size = line.parse().unwrap_or(0),
            "INSTALLDATE" => pkg.install_date_epoch = line.parse().ok(),
            "PACKAGER" => pkg.packager = Some(line.to_string()),
            "SHA256SUM" => pkg.sha256sum = Some(line.to_string()),
            "REASON" => {
                pkg.reason = if line == "1" {
                    InstallReason::Dependency
                } else {
                    InstallReason::Explicit
                };
            }
            "GROUPS" => pkg.groups.push(line.to_string()),
            "LICENSE" => pkg.licenses.push(line.to_string()),
            "DEPENDS" => pkg.depends.push(line.to_string()),
            "OPTDEPENDS" => pkg.optdepends.push(line.to_string()),
            "CONFLICTS" => pkg.conflicts.push(line.to_string()),
            "PROVIDES" => pkg.provides.push(line.to_string()),
            "REPLACES" => pkg.replaces.push(line.to_string()),
            _ => {}
        }
    }

    if pkg.name.is_empty() || pkg.version.is_empty() {
        None
    } else {
        Some(pkg)
    }
}

/// In-memory Arch Linux local & sync package database index.
#[derive(Debug, Clone, Default)]
pub struct PackageDatabase {
    pub local: BTreeMap<String, AlpmPackage>,
    pub sync: BTreeMap<String, AlpmPackage>,
}

impl PackageDatabase {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads installed packages from `/var/lib/pacman/local` (or custom root for testing).
    pub fn load_local_dir(local_root: &Path) -> Self {
        let mut db = Self::new();
        let Ok(entries) = fs::read_dir(local_root) else {
            return db;
        };
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let desc_path = entry.path().join("desc");
            let Ok(mut combined) = fs::read_to_string(&desc_path) else {
                continue;
            };
            let depends_path = entry.path().join("depends");
            if let Ok(deps) = fs::read_to_string(depends_path) {
                combined.push('\n');
                combined.push_str(&deps);
            }
            if let Some(pkg) = parse_desc_text(&combined, "local", true) {
                db.insert_local(pkg);
            }
        }
        db
    }

    pub fn insert_local(&mut self, mut pkg: AlpmPackage) {
        pkg.installed = true;
        self.local.insert(pkg.name.clone(), pkg);
    }

    pub fn insert_sync(&mut self, mut pkg: AlpmPackage) {
        pkg.installed = self.local.contains_key(&pkg.name);
        self.sync.insert(pkg.name.clone(), pkg);
    }

    /// Computes all upgradable packages where `vercmp(sync.version, local.version) == Greater`.
    pub fn available_updates(&self) -> Vec<UpdateCandidate> {
        let mut updates = Vec::new();
        for (name, inst) in &self.local {
            if let Some(avail) = self.sync.get(name) {
                if vercmp(&avail.version, &inst.version) == Ordering::Greater {
                    updates.push(UpdateCandidate {
                        name: name.clone(),
                        repo: avail.repo.clone(),
                        old_version: inst.version.clone(),
                        new_version: avail.version.clone(),
                        download_bytes: avail.compressed_size,
                        net_size_delta_bytes: avail.installed_size as i64 - inst.installed_size as i64,
                    });
                }
            }
        }
        updates.sort_by(|a, b| a.name.cmp(&b.name));
        updates
    }

    /// Searches local and/or sync packages by substring across name, description, and groups.
    pub fn search(&self, pattern: &str, installed_only: bool, limit: usize) -> Vec<AlpmPackage> {
        let q = pattern.trim().to_ascii_lowercase();
        let mut merged: BTreeMap<String, AlpmPackage> = BTreeMap::new();

        if !installed_only {
            for (k, v) in &self.sync {
                let mut item = v.clone();
                item.installed = self.local.contains_key(k);
                merged.insert(k.clone(), item);
            }
        }
        for (k, v) in &self.local {
            merged.insert(k.clone(), v.clone());
        }

        let mut results: Vec<AlpmPackage> = merged
            .into_values()
            .filter(|p| {
                if q.is_empty() {
                    return true;
                }
                p.name.to_ascii_lowercase().contains(&q)
                    || p.description.to_ascii_lowercase().contains(&q)
                    || p.groups.iter().any(|g| g.to_ascii_lowercase().contains(&q))
            })
            .collect();

        results.sort_by(|a, b| {
            let a_exact = a.name.eq_ignore_ascii_case(&q);
            let b_exact = b.name.eq_ignore_ascii_case(&q);
            b_exact
                .cmp(&a_exact)
                .then_with(|| b.installed.cmp(&a.installed))
                .then_with(|| a.name.cmp(&b.name))
        });
        if limit > 0 {
            results.truncate(limit);
        }
        results
    }
}
