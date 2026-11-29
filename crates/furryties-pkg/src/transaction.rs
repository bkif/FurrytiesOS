//! High-level transactional package manager coordinator tying together ALPM DB,
//! dependency solver, AUR PKGBUILD security gate, Btrfs snapshots, and IPC summaries.

use crate::alpm::{AlpmPackage, PackageDatabase, UpdateCandidate};
use crate::aur::{audit_pkgbuild, AurPackageInfo, PkgbuildAuditReport};
use crate::resolver::{find_orphans, solve_install, solve_remove, SolvedTransaction, SolverError};
use crate::snapshots::{plan_pre_transaction_snapshot, SnapshotCatalog, SnapshotRecord};
use chrono::Utc;
use furryties_ipc::app_types::{
    PackageActionKind, PackageQuery, PackageRecord, PackageTransactionSummary, ServiceState,
};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Complete dry-run or committed package transaction blueprint.
#[derive(Debug, Clone)]
pub struct PlannedTransaction {
    pub summary: PackageTransactionSummary,
    pub solved: SolvedTransaction,
    pub snapshot: Option<SnapshotRecord>,
    pub shell_commands: Vec<String>,
}

/// Core `furryties-pkg` engine state.
pub struct PackageManager {
    pub db: PackageDatabase,
    pub snapshots: SnapshotCatalog,
    pub snapshots_root: PathBuf,
    pub aur_cache: Vec<AurPackageInfo>,
    pub last_audit: Option<PkgbuildAuditReport>,
    pub last_plan: Option<PlannedTransaction>,
    pub state: ServiceState<()>,
}

impl PackageManager {
    pub fn new(db: PackageDatabase, snapshots_root: impl AsRef<Path>) -> Self {
        let root = snapshots_root.as_ref().to_path_buf();
        let catalog = SnapshotCatalog::load_or_empty(root.join("furryties-manifest.json"));
        let state = if db.local.is_empty() && db.sync.is_empty() {
            ServiceState::Empty
        } else {
            ServiceState::Ready(())
        };
        Self {
            db,
            snapshots: catalog,
            snapshots_root: root,
            aur_cache: Vec::new(),
            last_audit: None,
            last_plan: None,
            state,
        }
    }

    pub fn from_system_pacman() -> Self {
        let local_path = Path::new("/var/lib/pacman/local");
        let db = PackageDatabase::load_local_dir(local_path);
        let mut mgr = Self::new(db, Path::new("/.snapshots"));
        if !local_path.exists() {
            mgr.state = ServiceState::HardwareFallback {
                data: (),
                reason: "/var/lib/pacman/local not found (non-Arch host environment)".into(),
            };
        }
        mgr
    }

    /// Queries packages using the shared IPC [`PackageQuery`] contract.
    pub fn query(&self, q: &PackageQuery) -> Vec<PackageRecord> {
        let limit = if q.limit == 0 { 50 } else { q.limit };
        if q.orphans_only {
            return find_orphans(&self.db)
                .into_iter()
                .take(limit)
                .map(|p| p.to_ipc_record(None))
                .collect();
        }
        if q.updates_only {
            return self
                .db
                .available_updates()
                .into_iter()
                .filter(|u| {
                    q.pattern.is_empty()
                        || u.name
                            .to_ascii_lowercase()
                            .contains(&q.pattern.to_ascii_lowercase())
                })
                .take(limit)
                .filter_map(|u| {
                    self.db
                        .local
                        .get(&u.name)
                        .map(|p| p.to_ipc_record(Some(u.new_version)))
                })
                .collect();
        }

        let updates_map: std::collections::BTreeMap<String, String> = self
            .db
            .available_updates()
            .into_iter()
            .map(|u| (u.name, u.new_version))
            .collect();

        let mut records: Vec<PackageRecord> = self
            .db
            .search(&q.pattern, q.installed_only, limit)
            .into_iter()
            .map(|p| {
                let avail = updates_map.get(&p.name).cloned();
                p.to_ipc_record(avail)
            })
            .collect();

        if q.include_aur {
            let needle = q.pattern.trim().to_ascii_lowercase();
            for aur in &self.aur_cache {
                if needle.is_empty() || aur.name.to_ascii_lowercase().contains(&needle) {
                    let installed = self.db.local.contains_key(&aur.name);
                    records.push(aur.to_ipc_record(installed));
                }
            }
            records.truncate(limit);
        }

        records
    }

    pub fn updates(&self) -> Vec<UpdateCandidate> {
        self.db.available_updates()
    }

    pub fn orphans(&self) -> Vec<AlpmPackage> {
        find_orphans(&self.db)
    }

    /// Runs the static PKGBUILD security auditor and caches the result for UI inspection.
    pub fn audit_aur_pkgbuild(&mut self, pkgbuild_text: &str) -> PkgbuildAuditReport {
        let rep = audit_pkgbuild(pkgbuild_text);
        self.last_audit = Some(rep.clone());
        rep
    }

    /// Plans an install or removal transaction with dependency resolution and optional Btrfs snapshot.
    pub fn plan_transaction(
        &mut self,
        packages: &[String],
        remove: bool,
        cascade_remove: bool,
        create_snapshot: bool,
    ) -> Result<PlannedTransaction, SolverError> {
        let solved = if remove {
            solve_remove(&self.db, packages, cascade_remove)?
        } else {
            solve_install(&self.db, packages)?
        };

        let mut cmds = Vec::new();
        let (snapshot, snapshot_name) = if create_snapshot {
            let reason = if remove { "remove" } else { "install" };
            let (rec, snap_cmds) =
                plan_pre_transaction_snapshot(&self.snapshots_root, reason, packages, Utc::now());
            cmds.extend(snap_cmds);
            let name = rec.name.clone();
            (Some(rec), Some(name))
        } else {
            (None, None)
        };

        let action = if remove {
            cmds.push(format!(
                "pacman -Rns --noconfirm {}",
                solved.remove_order.join(" ")
            ));
            PackageActionKind::Remove
        } else {
            cmds.push(format!(
                "pacman -S --needed --noconfirm {}",
                solved.install_order.join(" ")
            ));
            let is_upgrade = solved
                .install_order
                .iter()
                .any(|p| self.db.local.contains_key(p));
            if is_upgrade {
                PackageActionKind::Upgrade
            } else {
                PackageActionKind::Install
            }
        };

        let target_list = if remove {
            solved.remove_order.clone()
        } else {
            solved.install_order.clone()
        };

        let summary = PackageTransactionSummary {
            transaction_id: Uuid::new_v4(),
            action,
            packages: target_list,
            snapshot_name,
            download_bytes: solved.download_bytes,
            net_install_delta_bytes: solved.net_install_delta_bytes,
            dry_run: true,
            succeeded: true,
            message: format!(
                "Planned {:?} ({} pkg(s), {} commands)",
                action,
                if remove {
                    solved.remove_order.len()
                } else {
                    solved.install_order.len()
                },
                cmds.len()
            ),
        };

        let planned = PlannedTransaction {
            summary,
            solved,
            snapshot,
            shell_commands: cmds,
        };
        self.last_plan = Some(planned.clone());
        Ok(planned)
    }
}
