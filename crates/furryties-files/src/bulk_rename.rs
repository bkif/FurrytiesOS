//! Interactive regex & template bulk file renamer for `furryties-files`.
//!
//! Features:
//! - Regex search & capture-group replacement (`$1`, `$2`, named groups)
//! - Sequential counter templates (`{n}`, `{n:03}`) with configurable start & step
//! - Case transforms (`Keep`, `Lower`, `Upper`, `Title`, `Snake`, `Kebab`)
//! - Optional extension preservation so regex edits only touch the file stem
//! - Pre-flight validation rejecting collisions, path-separator escapes, and
//!   existing destination overwrites
//! - Cycle-safe two-phase execution (handles `a.txt -> b.txt` + `b.txt -> a.txt`
//!   swaps via temporary staging) plus transactional undo journal

use anyhow::{Context, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Optional casing pass applied after regex substitution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RenameCaseTransform {
    #[default]
    Keep,
    Lower,
    Upper,
    Title,
    Snake,
    Kebab,
}

/// Configuration driving a [`BulkRenamePlan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkRenameSpec {
    pub pattern: String,
    pub replacement: String,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub preserve_extension: bool,
    pub case_transform: RenameCaseTransform,
    pub counter_start: usize,
    pub counter_step: usize,
}

impl Default for BulkRenameSpec {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            replacement: String::new(),
            use_regex: true,
            case_sensitive: true,
            preserve_extension: true,
            case_transform: RenameCaseTransform::Keep,
            counter_start: 1,
            counter_step: 1,
        }
    }
}

/// Validation status for one planned file rename item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenameItemStatus {
    Ready,
    Unchanged,
    Conflict(String),
    InvalidName(String),
}

/// One row in the dry-run bulk rename preview table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenamePlanItem {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub old_name: String,
    pub new_name: String,
    pub status: RenameItemStatus,
}

/// Complete dry-run plan computed before touching the filesystem.
#[derive(Debug, Clone, Default)]
pub struct BulkRenamePlan {
    pub items: Vec<RenamePlanItem>,
}

impl BulkRenamePlan {
    pub fn ready_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == RenameItemStatus::Ready)
            .count()
    }

    pub fn conflict_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    RenameItemStatus::Conflict(_) | RenameItemStatus::InvalidName(_)
                )
            })
            .count()
    }

    pub fn is_safe_to_execute(&self) -> bool {
        self.conflict_count() == 0 && self.ready_count() > 0
    }
}

/// Executed rename journal allowing atomic rollback (`undo`).
#[derive(Debug, Clone, Default)]
pub struct RenameTransactionJournal {
    pub applied_pairs: Vec<(PathBuf, PathBuf)>,
}

impl RenameTransactionJournal {
    /// Reverses all applied renames using cycle-safe two-phase staging.
    pub fn rollback(&self) -> Result<usize> {
        let reversed: Vec<(PathBuf, PathBuf)> = self
            .applied_pairs
            .iter()
            .rev()
            .map(|(src, dst)| (dst.clone(), src.clone()))
            .collect();
        execute_two_phase_renames(&reversed)
    }
}

/// Builds a validated dry-run [`BulkRenamePlan`] for `sources` without modifying disk.
pub fn plan_bulk_rename(sources: &[PathBuf], spec: &BulkRenameSpec) -> Result<BulkRenamePlan> {
    let compiled_re: Option<Regex> = if !spec.pattern.is_empty() {
        let pat = if spec.use_regex {
            spec.pattern.clone()
        } else {
            regex::escape(&spec.pattern)
        };
        Some(
            RegexBuilder::new(&pat)
                .case_insensitive(!spec.case_sensitive)
                .build()
                .with_context(|| format!("invalid bulk-rename pattern `{}`", spec.pattern))?,
        )
    } else {
        None
    };

    let source_set: HashSet<PathBuf> = sources.iter().cloned().collect();
    let mut items = Vec::with_capacity(sources.len());
    let mut dest_counts: HashMap<PathBuf, usize> = HashMap::new();

    for (idx, src) in sources.iter().enumerate() {
        let old_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let counter_val = spec
            .counter_start
            .saturating_add(idx.saturating_mul(spec.counter_step.max(1)));

        let new_name = compute_new_filename(&old_name, compiled_re.as_ref(), spec, counter_val);
        let destination = parent.join(&new_name);

        let status = if new_name.is_empty()
            || new_name == "."
            || new_name == ".."
            || new_name.contains('/')
            || new_name.contains('\\')
            || new_name.contains('\0')
        {
            RenameItemStatus::InvalidName(format!("invalid target filename `{new_name}`"))
        } else if destination == *src {
            RenameItemStatus::Unchanged
        } else if destination.exists() && !source_set.contains(&destination) {
            RenameItemStatus::Conflict(format!(
                "destination already exists: {}",
                destination.display()
            ))
        } else {
            RenameItemStatus::Ready
        };

        *dest_counts.entry(destination.clone()).or_insert(0) += 1;
        items.push(RenamePlanItem {
            source: src.clone(),
            destination,
            old_name,
            new_name,
            status,
        });
    }

    // Mark duplicate target collisions across the batch
    for item in &mut items {
        if dest_counts.get(&item.destination).copied().unwrap_or(0) > 1 {
            item.status = RenameItemStatus::Conflict(format!(
                "multiple files map to `{}`",
                item.new_name
            ));
        }
    }

    Ok(BulkRenamePlan { items })
}

/// Executes a validated [`BulkRenamePlan`] atomically via two-phase temporary staging
/// so circular swaps (`a -> b`, `b -> a`) never overwrite each other.
pub fn execute_bulk_rename(plan: &BulkRenamePlan) -> Result<RenameTransactionJournal> {
    if plan.conflict_count() > 0 {
        anyhow::bail!(
            "cannot execute bulk rename plan with {} unresolved conflicts",
            plan.conflict_count()
        );
    }
    let pairs: Vec<(PathBuf, PathBuf)> = plan
        .items
        .iter()
        .filter(|i| i.status == RenameItemStatus::Ready)
        .map(|i| (i.source.clone(), i.destination.clone()))
        .collect();
    execute_two_phase_renames(&pairs)?;
    Ok(RenameTransactionJournal {
        applied_pairs: pairs,
    })
}

fn execute_two_phase_renames(pairs: &[(PathBuf, PathBuf)]) -> Result<usize> {
    if pairs.is_empty() {
        return Ok(0);
    }
    let pid = std::process::id();
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());

    // Phase 1: move every source to a unique sibling staging path
    for (idx, (src, dst)) in pairs.iter().enumerate() {
        let parent = src.parent().unwrap_or_else(|| Path::new("."));
        let tmp = parent.join(format!(".furryties-rename-{pid}-{idx}.tmp"));
        if let Err(err) = std::fs::rename(src, &tmp) {
            // Best-effort undo of already staged files
            for (orig_src, orig_tmp, _) in staged.into_iter().rev() {
                let _ = std::fs::rename(&orig_tmp, &orig_src);
            }
            return Err(err).with_context(|| {
                format!("phase 1 staging failed: {} -> {}", src.display(), tmp.display())
            });
        }
        staged.push((src.clone(), tmp, dst.clone()));
    }

    // Phase 2: move every staged file into its final destination
    let mut completed: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(staged.len());
    for (idx, (_orig_src, tmp, dst)) in staged.iter().enumerate() {
        if let Err(err) = std::fs::rename(tmp, dst) {
            // Roll back completed phase-2 moves and remaining staged files
            for (done_orig, done_dst) in completed.into_iter().rev() {
                let _ = std::fs::rename(&done_dst, &done_orig);
            }
            for (rem_orig, rem_tmp, _) in &staged[idx..] {
                let _ = std::fs::rename(rem_tmp, rem_orig);
            }
            return Err(err).with_context(|| {
                format!("phase 2 commit failed: {} -> {}", tmp.display(), dst.display())
            });
        }
        completed.push((staged[idx].0.clone(), dst.clone()));
    }

    Ok(completed.len())
}

fn compute_new_filename(
    old_name: &str,
    re: Option<&Regex>,
    spec: &BulkRenameSpec,
    counter_val: usize,
) -> String {
    let (target_part, ext_suffix) = if spec.preserve_extension {
        split_stem_and_ext(old_name)
    } else {
        (old_name.to_string(), String::new())
    };

    let expanded_repl = expand_counter_tokens(&spec.replacement, counter_val);
    let substituted = match re {
        Some(regex) => {
            if spec.use_regex {
                regex
                    .replace_all(&target_part, expanded_repl.as_str())
                    .into_owned()
            } else {
                regex
                    .replace_all(&target_part, regex::NoExpand(expanded_repl.as_str()))
                    .into_owned()
            }
        }
        None if !expanded_repl.is_empty() => expanded_repl,
        None => target_part,
    };

    let cased = apply_case_transform(&substituted, spec.case_transform);
    format!("{cased}{ext_suffix}")
}

fn split_stem_and_ext(name: &str) -> (String, String) {
    if let Some(dot_idx) = name.rfind('.') {
        if dot_idx > 0 {
            return (name[..dot_idx].to_string(), name[dot_idx..].to_string());
        }
    }
    (name.to_string(), String::new())
}

fn expand_counter_tokens(template: &str, counter: usize) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = template[i + 1..].find('}') {
                let token = &template[i + 1..i + 1 + rel_end];
                if token == "n" {
                    out.push_str(&counter.to_string());
                    i += rel_end + 2;
                    continue;
                }
                if let Some(width_str) = token.strip_prefix("n:0") {
                    if let Ok(width) = width_str.parse::<usize>() {
                        out.push_str(&format!("{counter:0width$}"));
                        i += rel_end + 2;
                        continue;
                    }
                }
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn apply_case_transform(input: &str, transform: RenameCaseTransform) -> String {
    match transform {
        RenameCaseTransform::Keep => input.to_string(),
        RenameCaseTransform::Lower => input.to_lowercase(),
        RenameCaseTransform::Upper => input.to_uppercase(),
        RenameCaseTransform::Title => split_words(input)
            .into_iter()
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase())
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        RenameCaseTransform::Snake => split_words(input)
            .into_iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("_"),
        RenameCaseTransform::Kebab => split_words(input)
            .into_iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("-"),
    }
}

fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;

    for ch in input.chars() {
        if ch.is_whitespace() || ch == '_' || ch == '-' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
        } else if ch.is_uppercase() && prev_lower && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
            cur.push(ch);
            prev_lower = false;
        } else {
            prev_lower = ch.is_lowercase();
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_counter_and_case_transforms_execute_and_rollback_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "furryties-bulk-rename-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let f1 = dir.join("IMG_2026_alpha.png");
        let f2 = dir.join("IMG_2026_beta.png");
        std::fs::write(&f1, b"one").unwrap();
        std::fs::write(&f2, b"two").unwrap();

        let spec = BulkRenameSpec {
            pattern: r"IMG_(\d+)_(.+)".into(),
            replacement: "shot_{n:03}_$2_$1".into(),
            use_regex: true,
            case_sensitive: true,
            preserve_extension: true,
            case_transform: RenameCaseTransform::Kebab,
            counter_start: 1,
            counter_step: 1,
        };

        let plan = plan_bulk_rename(&[f1.clone(), f2.clone()], &spec).unwrap();
        assert!(plan.is_safe_to_execute());
        assert_eq!(plan.items[0].new_name, "shot-001-alpha-2026.png");
        assert_eq!(plan.items[1].new_name, "shot-002-beta-2026.png");

        let journal = execute_bulk_rename(&plan).unwrap();
        assert!(dir.join("shot-001-alpha-2026.png").is_file());
        assert!(dir.join("shot-002-beta-2026.png").is_file());

        journal.rollback().unwrap();
        assert!(f1.is_file());
        assert!(f2.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_batch_collisions_and_rejects_path_traversal() {
        let sources = vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")];
        let spec = BulkRenameSpec {
            pattern: r".+".into(),
            replacement: "same".into(),
            ..Default::default()
        };
        let plan = plan_bulk_rename(&sources, &spec).unwrap();
        assert_eq!(plan.conflict_count(), 2);
        assert!(execute_bulk_rename(&plan).is_err());

        let traversal = BulkRenameSpec {
            pattern: r".+".into(),
            replacement: "../escape".into(),
            ..Default::default()
        };
        let bad_plan = plan_bulk_rename(&[PathBuf::from("/tmp/a.txt")], &traversal).unwrap();
        assert_eq!(bad_plan.conflict_count(), 1);
    }
}
