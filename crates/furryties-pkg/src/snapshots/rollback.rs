//! Transactional Btrfs rollback manifest store and safe recovery script generator.

use crate::snapshots::btrfs::SnapshotRecord;
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Persistent JSON manifest tracking FurrytiesOS pre-upgrade snapshots.
#[derive(Debug, Clone, Default)]
pub struct SnapshotCatalog {
    pub manifest_path: PathBuf,
    pub records: Vec<SnapshotRecord>,
}

impl SnapshotCatalog {
    pub fn load_or_empty(manifest_path: impl AsRef<Path>) -> Self {
        let path = manifest_path.as_ref().to_path_buf();
        let records = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<SnapshotRecord>>(&s).ok())
            .unwrap_or_default();
        Self {
            manifest_path: path,
            records,
        }
    }

    pub fn add(&mut self, rec: SnapshotRecord) {
        self.records.push(rec);
        self.records.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    }

    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.manifest_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp = self.manifest_path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(&self.records)?;
        fs::write(&tmp, payload).with_context(|| format!("failed writing {}", tmp.display()))?;
        fs::rename(&tmp, &self.manifest_path)?;
        Ok(())
    }

    pub fn find(&self, name: &str) -> Option<&SnapshotRecord> {
        self.records.iter().find(|r| r.name == name)
    }
}

/// Generates a safe, idempotent rollback script that swaps the active `@` Btrfs subvolume
/// to a read-write clone of `snapshot_name` while archiving the broken `@` and preserving `@home`.
pub fn generate_rollback_script(btrfs_root_device: &str, snapshot_name: &str) -> String {
    format!(
        "#!/usr/bin/env bash\n\
         set -euo pipefail\n\
         # FurrytiesOS Transactional Btrfs Rollback -> {snapshot_name}\n\
         MNT=$(mktemp -d /tmp/furryties-rollback.XXXXXX)\n\
         cleanup() {{ umount \"$MNT\" 2>/dev/null || true; rmdir \"$MNT\" 2>/dev/null || true; }}\n\
         trap cleanup EXIT\n\
         mount -o subvolid=5 {btrfs_root_device} \"$MNT\"\n\
         if [[ ! -d \"$MNT/@snapshots/{snapshot_name}\" ]]; then\n\
           echo \"Snapshot not found: @snapshots/{snapshot_name}\" >&2\n\
           exit 1\n\
         fi\n\
         BACKUP_NAME=\"@-broken-$(date +%Y%m%d-%H%M%S)\"\n\
         mv \"$MNT/@\" \"$MNT/$BACKUP_NAME\"\n\
         btrfs subvolume snapshot \"$MNT/@snapshots/{snapshot_name}\" \"$MNT/@\"\n\
         echo \"Rollback complete. Previous root preserved as $BACKUP_NAME. Reboot to activate.\"\n"
    )
}
