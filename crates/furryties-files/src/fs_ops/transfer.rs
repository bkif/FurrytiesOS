//! Safe batch file copy/move conflict planner, recursive directory transfer
//! executor, and reversible operation undo/redo journal.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// Strategy when a destination path already exists during copy or move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Skip,
    Overwrite,
    AutoRename,
}

/// Transfer kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    Copy,
    Move,
}

/// Planned single-item transfer step before execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTransfer {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub conflict_detected: bool,
    pub skipped: bool,
}

/// Summary report returned after executing a batch transfer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransferReport {
    pub files_processed: usize,
    pub dirs_created: usize,
    pub bytes_copied: u64,
    pub skipped: usize,
    pub completed_pairs: Vec<(PathBuf, PathBuf)>,
}

/// Reversible filesystem mutation stored in the undo stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    Rename { from: PathBuf, to: PathBuf },
    CreatedDir { path: PathBuf },
    Copied { created_paths: Vec<PathBuf> },
}

/// Bounded undo/redo stack for file manager mutations.
#[derive(Debug, Default)]
pub struct OperationJournal {
    undo_stack: Vec<UndoAction>,
    redo_stack: Vec<UndoAction>,
    pub max_depth: usize,
}

impl OperationJournal {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(8),
        }
    }

    pub fn record(&mut self, action: UndoAction) {
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(action);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Reverts the most recent recorded rename or mkdir operation on disk.
    pub async fn undo_last(&mut self) -> Result<Option<UndoAction>> {
        let Some(action) = self.undo_stack.pop() else {
            return Ok(None);
        };
        match &action {
            UndoAction::Rename { from, to } => {
                tokio::fs::rename(to, from)
                    .await
                    .with_context(|| format!("undo rename {} -> {}", to.display(), from.display()))?;
                self.redo_stack.push(action.clone());
            }
            UndoAction::CreatedDir { path } => {
                tokio::fs::remove_dir(path)
                    .await
                    .with_context(|| format!("undo mkdir {}", path.display()))?;
                self.redo_stack.push(action.clone());
            }
            UndoAction::Copied { created_paths } => {
                for p in created_paths.iter().rev() {
                    if let Ok(meta) = tokio::fs::metadata(p).await {
                        if meta.is_dir() {
                            let _ = tokio::fs::remove_dir_all(p).await;
                        } else {
                            let _ = tokio::fs::remove_file(p).await;
                        }
                    }
                }
            }
        }
        Ok(Some(action))
    }
}

/// Generates a collision-free sibling path (`foo (1).txt`, `foo (2).txt`, ...).
pub fn resolve_auto_rename(dst: &Path) -> PathBuf {
    if !dst.exists() {
        return dst.to_path_buf();
    }
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    let stem = dst
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("item");
    let ext = dst.extension().and_then(|e| e.to_str());

    for n in 1..10_000u32 {
        let candidate_name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dst.to_path_buf()
}

/// Builds a conflict-resolved transfer plan for moving/copying `sources` into `target_dir`.
pub fn plan_transfers(
    sources: &[PathBuf],
    target_dir: &Path,
    policy: ConflictPolicy,
) -> Vec<PlannedTransfer> {
    let mut plan = Vec::with_capacity(sources.len());
    for src in sources {
        let Some(file_name) = src.file_name() else {
            continue;
        };
        let raw_dst = target_dir.join(file_name);
        let conflict = raw_dst.exists();
        match (conflict, policy) {
            (true, ConflictPolicy::Skip) => plan.push(PlannedTransfer {
                source: src.clone(),
                destination: raw_dst,
                conflict_detected: true,
                skipped: true,
            }),
            (true, ConflictPolicy::AutoRename) => plan.push(PlannedTransfer {
                source: src.clone(),
                destination: resolve_auto_rename(&raw_dst),
                conflict_detected: true,
                skipped: false,
            }),
            _ => plan.push(PlannedTransfer {
                source: src.clone(),
                destination: raw_dst,
                conflict_detected: conflict,
                skipped: false,
            }),
        }
    }
    plan
}

/// Executes a transfer plan (`Copy` or `Move`) recursively, preventing self-nesting directory copies.
pub async fn execute_transfer(
    plan: &[PlannedTransfer],
    kind: TransferKind,
) -> Result<TransferReport> {
    let mut report = TransferReport::default();

    for item in plan {
        if item.skipped {
            report.skipped += 1;
            continue;
        }
        if item.source == item.destination {
            report.skipped += 1;
            continue;
        }
        if item.destination.starts_with(&item.source) {
            bail!(
                "refusing to transfer directory '{}' inside itself ('{}')",
                item.source.display(),
                item.destination.display()
            );
        }

        match kind {
            TransferKind::Copy => {
                copy_recursive(&item.source, &item.destination, &mut report).await?;
            }
            TransferKind::Move => {
                if tokio::fs::rename(&item.source, &item.destination).await.is_ok() {
                    report.files_processed += 1;
                } else {
                    copy_recursive(&item.source, &item.destination, &mut report).await?;
                    delete_path(&item.source).await?;
                }
            }
        }
        report
            .completed_pairs
            .push((item.source.clone(), item.destination.clone()));
    }

    Ok(report)
}

async fn copy_recursive(src: &Path, dst: &Path, report: &mut TransferReport) -> Result<()> {
    let meta = tokio::fs::metadata(src).await?;
    if !meta.is_dir() {
        let n = tokio::fs::copy(src, dst).await?;
        report.files_processed += 1;
        report.bytes_copied += n;
        return Ok(());
    }

    // Iterative BFS stack to avoid async recursion boxing.
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((cur_src, cur_dst)) = stack.pop() {
        tokio::fs::create_dir_all(&cur_dst).await?;
        report.dirs_created += 1;
        let mut rd = tokio::fs::read_dir(&cur_src).await?;
        while let Some(entry) = rd.next_entry().await? {
            let child_src = entry.path();
            let child_dst = cur_dst.join(entry.file_name());
            let child_meta = entry.metadata().await?;
            if child_meta.is_dir() {
                stack.push((child_src, child_dst));
            } else {
                let n = tokio::fs::copy(&child_src, &child_dst).await?;
                report.files_processed += 1;
                report.bytes_copied += n;
            }
        }
    }
    Ok(())
}

pub async fn copy_file(src: &Path, dst: &Path) -> Result<u64> {
    Ok(tokio::fs::copy(src, dst).await?)
}

pub async fn rename_path(src: &Path, dst: &Path) -> Result<()> {
    tokio::fs::rename(src, dst).await?;
    Ok(())
}

pub async fn delete_path(path: &Path) -> Result<()> {
    let meta = tokio::fs::symlink_metadata(path).await?;
    if meta.is_dir() {
        tokio::fs::remove_dir_all(path).await?;
    } else {
        tokio::fs::remove_file(path).await?;
    }
    Ok(())
}
