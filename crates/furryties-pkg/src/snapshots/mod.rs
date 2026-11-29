//! Pre-upgrade Btrfs snapshot and transactional rollback subsystem.

pub mod btrfs;
pub mod rollback;

pub use btrfs::{plan_pre_transaction_snapshot, select_prunable_snapshots, RetentionPolicy, SnapshotRecord};
pub use rollback::{generate_rollback_script, SnapshotCatalog};
