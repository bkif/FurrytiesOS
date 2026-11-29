//! Git repository status scanner powered by `git2` plus a standalone
//! `git status --porcelain=v2` parser with branch metadata, ahead/behind counts,
//! per-file badges, and recursive parent directory badge rollup.

use git2::{Repository, Status, StatusOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Git status badge displayed beside files and ancestor directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GitBadge {
    Ignored,
    Untracked,
    Added,
    Renamed,
    Deleted,
    Modified,
    Conflicted,
}

impl GitBadge {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Ignored => "I",
            Self::Untracked => "?",
            Self::Added => "A",
            Self::Renamed => "R",
            Self::Deleted => "D",
            Self::Modified => "M",
            Self::Conflicted => "!",
        }
    }
}

/// Complete repository summary displayed in the Furryties Files header & sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoStatusSummary {
    pub workdir: PathBuf,
    pub branch: String,
    pub head_short_oid: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub file_badges: HashMap<PathBuf, GitBadge>,
    pub dir_badges: HashMap<PathBuf, GitBadge>,
}

impl RepoStatusSummary {
    pub fn is_dirty(&self) -> bool {
        self.file_badges
            .values()
            .any(|b| !matches!(b, GitBadge::Ignored))
    }

    pub fn badge_for(&self, path: &Path) -> Option<GitBadge> {
        self.file_badges
            .get(path)
            .or_else(|| self.dir_badges.get(path))
            .copied()
    }

    pub fn branch_badge_text(&self) -> String {
        let mut s = format!("⎇ {}", self.branch);
        if self.ahead > 0 {
            s.push_str(&format!(" ↑{}", self.ahead));
        }
        if self.behind > 0 {
            s.push_str(&format!(" ↓{}", self.behind));
        }
        if self.is_dirty() {
            s.push('*');
        }
        s
    }
}

/// Scans the Git repository containing `dir` and returns the per-file badge map.
pub fn scan_git_status(dir: &Path) -> HashMap<PathBuf, GitBadge> {
    scan_repo_summary(dir)
        .map(|s| s.file_badges)
        .unwrap_or_default()
}

/// Scans full repository summary (branch, ahead/behind, file badges, and directory rollup).
pub fn scan_repo_summary(dir: &Path) -> Option<RepoStatusSummary> {
    let repo = Repository::discover(dir).ok()?;
    let workdir = repo.workdir()?.to_path_buf();

    let (branch, head_short_oid, ahead, behind) = match repo.head() {
        Ok(head) => {
            let name = if head.is_branch() {
                head.shorthand().unwrap_or("HEAD").to_string()
            } else {
                "detached".to_string()
            };
            let oid = head.target();
            let short = oid.map(|o| o.to_string().chars().take(7).collect());
            let (ah, bh) = compute_ahead_behind(&repo, &head).unwrap_or((0, 0));
            (name, short, ah, bh)
        }
        Err(_) => ("unborn".to_string(), None, 0, 0),
    };

    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true);
    let statuses = repo.statuses(Some(&mut opts)).ok()?;

    let mut file_badges = HashMap::new();
    for entry in statuses.iter() {
        let Some(rel) = entry.path() else { continue };
        let st = entry.status();
        let badge = if st.contains(Status::CONFLICTED) {
            GitBadge::Conflicted
        } else if st.contains(Status::WT_NEW) {
            GitBadge::Untracked
        } else if st.contains(Status::INDEX_NEW) {
            GitBadge::Added
        } else if st.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED) {
            GitBadge::Renamed
        } else if st.intersects(Status::INDEX_DELETED | Status::WT_DELETED) {
            GitBadge::Deleted
        } else if st.intersects(Status::WT_MODIFIED | Status::INDEX_MODIFIED) {
            GitBadge::Modified
        } else {
            continue;
        };
        file_badges.insert(workdir.join(rel), badge);
    }

    let dir_badges = rollup_directory_badges(&workdir, &file_badges);

    Some(RepoStatusSummary {
        workdir,
        branch,
        head_short_oid,
        ahead,
        behind,
        file_badges,
        dir_badges,
    })
}

fn compute_ahead_behind(repo: &Repository, head: &git2::Reference<'_>) -> Option<(usize, usize)> {
    let local_oid = head.target()?;
    let branch_name = head.shorthand()?;
    let branch = repo.find_branch(branch_name, git2::BranchType::Local).ok()?;
    let upstream = branch.upstream().ok()?;
    let upstream_oid = upstream.get().target()?;
    repo.graph_ahead_behind(local_oid, upstream_oid).ok()
}

/// Propagates the highest-severity file badge up to every parent directory inside `workdir`.
pub fn rollup_directory_badges(
    workdir: &Path,
    files: &HashMap<PathBuf, GitBadge>,
) -> HashMap<PathBuf, GitBadge> {
    let mut dirs: HashMap<PathBuf, GitBadge> = HashMap::new();
    for (file_path, &badge) in files {
        let mut cur = file_path.parent();
        while let Some(parent) = cur {
            if !parent.starts_with(workdir) {
                break;
            }
            dirs.entry(parent.to_path_buf())
                .and_modify(|existing| {
                    if badge > *existing {
                        *existing = badge;
                    }
                })
                .or_insert(badge);
            if parent == workdir {
                break;
            }
            cur = parent.parent();
        }
    }
    dirs
}

/// Parses `git status --porcelain=v2 --branch` stdout into a [`RepoStatusSummary`].
pub fn parse_porcelain_v2(workdir: &Path, output: &str) -> RepoStatusSummary {
    let mut summary = RepoStatusSummary {
        workdir: workdir.to_path_buf(),
        branch: "HEAD".into(),
        ..Default::default()
    };

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            summary.branch = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let trimmed = rest.trim();
            if trimmed != "(initial)" {
                summary.head_short_oid = Some(trimmed.chars().take(7).collect());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            let mut parts = rest.split_whitespace();
            if let Some(a) = parts.next().and_then(|s| s.strip_prefix('+')) {
                summary.ahead = a.parse().unwrap_or(0);
            }
            if let Some(b) = parts.next().and_then(|s| s.strip_prefix('-')) {
                summary.behind = b.parse().unwrap_or(0);
            }
        } else if let Some(rest) = line.strip_prefix("? ") {
            summary
                .file_badges
                .insert(workdir.join(rest.trim()), GitBadge::Untracked);
        } else if let Some(rest) = line.strip_prefix("! ") {
            summary
                .file_badges
                .insert(workdir.join(rest.trim()), GitBadge::Ignored);
        } else if line.starts_with("1 ") {
            let fields: Vec<&str> = line.splitn(9, ' ').collect();
            if fields.len() == 9 {
                let xy = fields[1];
                let path = workdir.join(fields[8]);
                let badge = if xy.contains('D') {
                    GitBadge::Deleted
                } else if xy.starts_with('A') {
                    GitBadge::Added
                } else {
                    GitBadge::Modified
                };
                summary.file_badges.insert(path, badge);
            }
        } else if line.starts_with("2 ") {
            let fields: Vec<&str> = line.splitn(10, ' ').collect();
            if fields.len() == 10 {
                let new_rel = fields[9].split('\t').next().unwrap_or(fields[9]);
                summary
                    .file_badges
                    .insert(workdir.join(new_rel), GitBadge::Renamed);
            }
        } else if line.starts_with("u ") {
            let fields: Vec<&str> = line.splitn(11, ' ').collect();
            if fields.len() == 11 {
                summary
                    .file_badges
                    .insert(workdir.join(fields[10]), GitBadge::Conflicted);
            }
        }
    }

    summary.dir_badges = rollup_directory_badges(workdir, &summary.file_badges);
    summary
}
