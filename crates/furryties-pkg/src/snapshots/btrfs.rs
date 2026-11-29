//! Pre-upgrade Btrfs snapshot planner, retention pruning, and atomic command generation.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Metadata describing a Btrfs system snapshot created before a package transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub name: String,
    pub path: PathBuf,
    pub created_at: DateTime<Utc>,
    pub reason: String,
    pub packages_affected: Vec<String>,
    pub read_only: bool,
    pub pinned: bool,
}

/// Retention policy governing how many snapshots to keep on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionPolicy {
    pub keep_latest: usize,
    pub max_age_days: i64,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            keep_latest: 12,
            max_age_days: 30,
        }
    }
}

/// Generates a deterministic read-only Btrfs snapshot name and shell command plan.
pub fn plan_pre_transaction_snapshot(
    snapshots_root: &Path,
    reason: &str,
    packages: &[String],
    now: DateTime<Utc>,
) -> (SnapshotRecord, Vec<String>) {
    let stamp = now.format("%Y%m%d-%H%M%S");
    let slug: String = reason
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .take(24)
        .collect();
    let name = format!("furryties-pre-{slug}-{stamp}");
    let path = snapshots_root.join(&name);

    let rec = SnapshotRecord {
        name: name.clone(),
        path: path.clone(),
        created_at: now,
        reason: reason.to_string(),
        packages_affected: packages.to_vec(),
        read_only: true,
        pinned: false,
    };

    let cmds = vec![
        format!("mkdir -p {}", snapshots_root.display()),
        format!("btrfs subvolume snapshot -r / {}", path.display()),
    ];
    (rec, cmds)
}

/// Evaluates `snapshots` against `policy` and returns snapshot names eligible for pruning.
pub fn select_prunable_snapshots(
    snapshots: &[SnapshotRecord],
    policy: RetentionPolicy,
    now: DateTime<Utc>,
) -> Vec<String> {
    let mut sorted: Vec<&SnapshotRecord> = snapshots.iter().collect();
    sorted.sort_by(|a, b| b.created_at.cmp(&a.created_at));

    let mut prunable = Vec::new();
    for (idx, snap) in sorted.iter().enumerate() {
        if snap.pinned {
            continue;
        }
        let age_days = (now - snap.created_at).num_days();
        if idx >= policy.keep_latest || age_days > policy.max_age_days {
            prunable.push(snap.name.clone());
        }
    }
    prunable
}
