//! `git2` repository status scanner tagging files as Modified, Added, Untracked, or Conflicted.

use git2::{Repository, Status, StatusOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Simplified Git badge for a file entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitBadge {
    Modified,
    Added,
    Untracked,
    Conflicted,
}

/// Scans the Git repository containing `dir` and returns a map of canonical paths to [`GitBadge`].
pub fn scan_git_status(dir: &Path) -> HashMap<PathBuf, GitBadge> {
    let mut map = HashMap::new();
    let Ok(repo) = Repository::discover(dir) else {
        return map;
    };
    let Some(workdir) = repo.workdir() else {
        return map;
    };
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(true);
    let Ok(statuses) = repo.statuses(Some(&mut opts)) else {
        return map;
    };

    for entry in statuses.iter() {
        let Some(rel) = entry.path() else { continue };
        let st = entry.status();
        let badge = if st.contains(Status::CONFLICTED) {
            GitBadge::Conflicted
        } else if st.contains(Status::WT_NEW) {
            GitBadge::Untracked
        } else if st.contains(Status::INDEX_NEW) {
            GitBadge::Added
        } else if st.intersects(Status::WT_MODIFIED | Status::INDEX_MODIFIED) {
            GitBadge::Modified
        } else {
            continue;
        };
        map.insert(workdir.join(rel), badge);
    }
    map
}
