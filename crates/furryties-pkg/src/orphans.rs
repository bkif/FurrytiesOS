//! Arch Linux `/var/lib/pacman/local/*/desc` parser, cascading orphan package
//! detector, explicit-vs-dependency footprint analyzer, and ALPM `vercmp`
//! upgrade drift advisor for `furryties-pkg`.

use crate::alpm::version::vercmp;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Pacman `%REASON%` install reason (`0` = explicit, `1` = installed as dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InstallReason {
    #[default]
    Explicit,
    Dependency,
}

/// Complete record parsed from one Arch Linux `/var/lib/pacman/local/<pkg>-<ver>/desc` file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PacmanDescRecord {
    pub name: String,
    pub version: String,
    pub base: Option<String>,
    pub desc: String,
    pub url: Option<String>,
    pub arch: String,
    pub builddate: Option<i64>,
    pub installdate: Option<i64>,
    pub packager: Option<String>,
    pub size_bytes: u64,
    pub reason: InstallReason,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub groups: Vec<String>,
}

/// Parses an authentic Arch Linux pacman local database `desc` file.
pub fn parse_pacman_desc(raw: &str) -> Option<PacmanDescRecord> {
    let mut rec = PacmanDescRecord::default();
    let mut current_section: Option<&str> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            current_section = None;
            continue;
        }
        if trimmed.starts_with('%') && trimmed.ends_with('%') && trimmed.len() >= 3 {
            current_section = Some(trimmed);
            continue;
        }

        match current_section {
            Some("%NAME%") => rec.name = trimmed.to_string(),
            Some("%VERSION%") => rec.version = trimmed.to_string(),
            Some("%BASE%") => rec.base = Some(trimmed.to_string()),
            Some("%DESC%") => rec.desc = trimmed.to_string(),
            Some("%URL%") => rec.url = Some(trimmed.to_string()),
            Some("%ARCH%") => rec.arch = trimmed.to_string(),
            Some("%BUILDDATE%") => rec.builddate = trimmed.parse::<i64>().ok(),
            Some("%INSTALLDATE%") => rec.installdate = trimmed.parse::<i64>().ok(),
            Some("%PACKAGER%") => rec.packager = Some(trimmed.to_string()),
            Some("%SIZE%") => rec.size_bytes = trimmed.parse::<u64>().unwrap_or(0),
            Some("%REASON%") => {
                rec.reason = if trimmed == "1" {
                    InstallReason::Dependency
                } else {
                    InstallReason::Explicit
                };
            }
            Some("%DEPENDS%") => rec.depends.push(trimmed.to_string()),
            Some("%OPTDEPENDS%") => rec.optdepends.push(trimmed.to_string()),
            Some("%PROVIDES%") => rec.provides.push(trimmed.to_string()),
            Some("%CONFLICTS%") => rec.conflicts.push(trimmed.to_string()),
            Some("%REPLACES%") => rec.replaces.push(trimmed.to_string()),
            Some("%GROUPS%") => rec.groups.push(trimmed.to_string()),
            _ => {}
        }
    }

    if rec.name.is_empty() || rec.version.is_empty() {
        None
    } else {
        Some(rec)
    }
}

/// Scans `/var/lib/pacman/local` (or a custom test root) and parses every valid `desc` record.
pub fn scan_pacman_local_db(local_dir: &Path) -> std::io::Result<Vec<PacmanDescRecord>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(local_dir)? {
        let entry = entry?;
        let desc_path = entry.path().join("desc");
        if desc_path.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&desc_path) {
                if let Some(rec) = parse_pacman_desc(&raw) {
                    out.push(rec);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Strips ALPM version operators (`>=`, `<=`, `=`, `>`, `<`) and optional descriptions (`: ...`)
/// to return the bare package or virtual provide name.
pub fn dep_base_name(spec: &str) -> &str {
    let no_desc = spec.split(':').next().unwrap_or(spec).trim();
    for op in [">=", "<=", "=", ">", "<"] {
        if let Some((name, _)) = no_desc.split_once(op) {
            return name.trim();
        }
    }
    no_desc
}

/// One unreferenced dependency package eligible for `pacman -Rns` cleanup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanCandidate {
    pub name: String,
    pub version: String,
    pub size_bytes: u64,
    /// `true` if directly unreferenced right now; `false` if orphaned only after
    /// removing top-level orphans (cascading reclaim).
    pub direct_orphan: bool,
    pub description: String,
}

/// Complete orphan & disk-footprint analysis across an installed Arch package set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanReport {
    pub orphans: Vec<OrphanCandidate>,
    pub direct_orphan_count: usize,
    pub cascade_orphan_count: usize,
    pub total_reclaimable_bytes: u64,
    pub explicit_count: usize,
    pub explicit_bytes: u64,
    pub dependency_count: usize,
    pub dependency_bytes: u64,
}

impl OrphanReport {
    /// Generates a safe `pacman -Rns` argument list for all direct orphans.
    pub fn pacman_remove_argv(&self) -> Vec<String> {
        let mut argv = vec!["pacman".to_string(), "-Rns".to_string()];
        for cand in self.orphans.iter().filter(|c| c.direct_orphan) {
            argv.push(cand.name.clone());
        }
        argv
    }

    pub fn reclaimable_mib(&self) -> f64 {
        (self.total_reclaimable_bytes as f64) / (1024.0 * 1024.0)
    }
}

/// Analyzes installed pacman records to identify both direct orphans (`pacman -Qdt`)
/// and cascading orphans that become unreferenced once direct orphans are pruned.
pub fn analyze_orphans(records: &[PacmanDescRecord]) -> OrphanReport {
    let mut explicit_count = 0usize;
    let mut explicit_bytes = 0u64;
    let mut dependency_count = 0usize;
    let mut dependency_bytes = 0u64;

    let mut by_name: HashMap<&str, &PacmanDescRecord> = HashMap::with_capacity(records.len());
    let mut providers: HashMap<&str, Vec<&str>> = HashMap::new();

    for rec in records {
        by_name.insert(rec.name.as_str(), rec);
        providers
            .entry(rec.name.as_str())
            .or_default()
            .push(rec.name.as_str());
        for prov in &rec.provides {
            let base = dep_base_name(prov);
            if !base.is_empty() {
                providers.entry(base).or_default().push(rec.name.as_str());
            }
        }
        match rec.reason {
            InstallReason::Explicit => {
                explicit_count += 1;
                explicit_bytes += rec.size_bytes;
            }
            InstallReason::Dependency => {
                dependency_count += 1;
                dependency_bytes += rec.size_bytes;
            }
        }
    }

    let mut alive: HashSet<&str> = by_name.keys().copied().collect();
    let mut orphans = Vec::new();
    let mut wave = 0usize;

    loop {
        let mut required_targets: HashSet<&str> = HashSet::new();
        for &pkg_name in &alive {
            let rec = by_name[pkg_name];
            for dep in &rec.depends {
                let base = dep_base_name(dep);
                if let Some(targets) = providers.get(base) {
                    for &target in targets {
                        if target != pkg_name && alive.contains(target) {
                            required_targets.insert(target);
                        }
                    }
                }
            }
        }

        let mut newly_pruned: Vec<&PacmanDescRecord> = alive
            .iter()
            .filter_map(|&name| {
                let rec = by_name[name];
                if rec.reason == InstallReason::Dependency && !required_targets.contains(name) {
                    Some(rec)
                } else {
                    None
                }
            })
            .collect();

        if newly_pruned.is_empty() {
            break;
        }

        newly_pruned.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.cmp(&b.name)));
        for rec in newly_pruned {
            alive.remove(rec.name.as_str());
            orphans.push(OrphanCandidate {
                name: rec.name.clone(),
                version: rec.version.clone(),
                size_bytes: rec.size_bytes,
                direct_orphan: wave == 0,
                description: rec.desc.clone(),
            });
        }
        wave += 1;
    }

    let direct_orphan_count = orphans.iter().filter(|c| c.direct_orphan).count();
    let cascade_orphan_count = orphans.len().saturating_sub(direct_orphan_count);
    let total_reclaimable_bytes: u64 = orphans.iter().map(|c| c.size_bytes).sum();

    OrphanReport {
        orphans,
        direct_orphan_count,
        cascade_orphan_count,
        total_reclaimable_bytes,
        explicit_count,
        explicit_bytes,
        dependency_count,
        dependency_bytes,
    }
}

/// Classification of a local package version compared against a remote sync repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriftStatus {
    UpgradeAvailable,
    LocalNewerThanSync,
    UpToDate,
}

/// Per-package sync drift result produced by [`detect_upgrade_drift`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeDriftEntry {
    pub name: String,
    pub local_version: String,
    pub sync_version: String,
    pub status: DriftStatus,
}

/// Compares locally installed package versions against sync DB target versions using
/// exact Arch Linux `alpm::version::vercmp`.
pub fn detect_upgrade_drift(
    local: &[PacmanDescRecord],
    sync_versions: &HashMap<String, String>,
) -> Vec<UpgradeDriftEntry> {
    let mut entries = Vec::new();
    for rec in local {
        let Some(remote_ver) = sync_versions.get(&rec.name) else {
            continue;
        };
        let status = match vercmp(&rec.version, remote_ver) {
            Ordering::Less => DriftStatus::UpgradeAvailable,
            Ordering::Greater => DriftStatus::LocalNewerThanSync,
            Ordering::Equal => DriftStatus::UpToDate,
        };
        if status != DriftStatus::UpToDate {
            entries.push(UpgradeDriftEntry {
                name: rec.name.clone(),
                local_version: rec.version.clone(),
                sync_version: remote_ver.clone(),
                status,
            });
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pacman_desc_and_orphan_cascade() {
        let app_desc = r#"%NAME%
furryties-compositor

%VERSION%
1.0.0-1

%DESC%
Wayland compositor

%SIZE%
10485760

%DEPENDS%
wayland>=1.22
"#;
        let wayland_desc = r#"%NAME%
wayland

%VERSION%
1.23.0-1

%SIZE%
2097152

%REASON%
1
"#;
        let unused_top_desc = r#"%NAME%
old-codec

%VERSION%
2.1-1

%SIZE%
5242880

%REASON%
1

%DEPENDS%
old-sublib
"#;
        let unused_leaf_desc = r#"%NAME%
old-sublib

%VERSION%
0.9-1

%SIZE%
1048576

%REASON%
1
"#;

        let recs: Vec<PacmanDescRecord> = [app_desc, wayland_desc, unused_top_desc, unused_leaf_desc]
            .iter()
            .map(|raw| parse_pacman_desc(raw).expect("valid desc"))
            .collect();

        let report = analyze_orphans(&recs);
        assert_eq!(report.explicit_count, 1);
        assert_eq!(report.dependency_count, 3);
        assert_eq!(report.direct_orphan_count, 1);
        assert_eq!(report.cascade_orphan_count, 1);
        assert_eq!(report.total_reclaimable_bytes, 6_291_456);
        assert_eq!(
            report.pacman_remove_argv(),
            vec!["pacman", "-Rns", "old-codec"]
        );
    }

    #[test]
    fn upgrade_drift_uses_alpm_vercmp() {
        let local = vec![
            PacmanDescRecord {
                name: "mesa".into(),
                version: "1:24.2.1-1".into(),
                ..Default::default()
            },
            PacmanDescRecord {
                name: "linux".into(),
                version: "6.11.5.arch1-1".into(),
                ..Default::default()
            },
            PacmanDescRecord {
                name: "custom-pkg".into(),
                version: "2.0.0-2".into(),
                ..Default::default()
            },
        ];
        let mut sync = HashMap::new();
        sync.insert("mesa".into(), "1:24.3.0-1".into());
        sync.insert("linux".into(), "6.11.5.arch1-1".into());
        sync.insert("custom-pkg".into(), "2.0.0-1".into());

        let drift = detect_upgrade_drift(&local, &sync);
        assert_eq!(drift.len(), 2);
        assert_eq!(drift[0].name, "custom-pkg");
        assert_eq!(drift[0].status, DriftStatus::LocalNewerThanSync);
        assert_eq!(drift[1].name, "mesa");
        assert_eq!(drift[1].status, DriftStatus::UpgradeAvailable);
    }
}
