//! Dependency DAG topological planner, ALPM version-constraint solver, virtual
//! `provides` resolver, conflict/cycle detector, and Btrfs pre-upgrade snapshot
//! command planner for `furryties-pkg`.

use crate::alpm::version::vercmp;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Relational operator inside an Arch Linux dependency constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VersionOp {
    Any,
    Eq,
    Ge,
    Le,
    Gt,
    Lt,
}

/// Parsed ALPM dependency constraint (e.g. `wayland>=1.22.0-1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepConstraint {
    pub name: String,
    pub op: VersionOp,
    pub version: Option<String>,
}

impl DepConstraint {
    /// Parses a dependency string such as `glibc>=2.39`, `sh`, or `vulkan-driver=1.3`.
    pub fn parse(raw: &str) -> Self {
        let spec = raw.split(':').next().unwrap_or(raw).trim();
        for (tok, op) in [
            (">=", VersionOp::Ge),
            ("<=", VersionOp::Le),
            ("=", VersionOp::Eq),
            (">", VersionOp::Gt),
            ("<", VersionOp::Lt),
        ] {
            if let Some((name, ver)) = spec.split_once(tok) {
                return Self {
                    name: name.trim().to_string(),
                    op,
                    version: Some(ver.trim().to_string()),
                };
            }
        }
        Self {
            name: spec.to_string(),
            op: VersionOp::Any,
            version: None,
        }
    }

    /// Evaluates whether a candidate package version satisfies this constraint via ALPM `vercmp`.
    pub fn is_satisfied_by(&self, candidate_version: &str) -> bool {
        let Some(ref required) = self.version else {
            return true;
        };
        let ord = vercmp(candidate_version, required);
        match self.op {
            VersionOp::Any => true,
            VersionOp::Eq => ord == Ordering::Equal,
            VersionOp::Ge => ord != Ordering::Less,
            VersionOp::Le => ord != Ordering::Greater,
            VersionOp::Gt => ord == Ordering::Greater,
            VersionOp::Lt => ord == Ordering::Less,
        }
    }
}

/// Package descriptor registered inside [`PackageDagPlanner`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DagPackageMeta {
    pub name: String,
    pub version: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub depends: Vec<String>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
}

/// Errors emitted when a requested transaction cannot be satisfied cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DagPlanError {
    UnresolvedDependency {
        requested_by: String,
        constraint: String,
    },
    ConflictDetected {
        package_a: String,
        package_b: String,
        reason: String,
    },
    CyclicDependencies {
        cycle_nodes: Vec<String>,
    },
    ProtectedDependents {
        target: String,
        required_by: Vec<String>,
    },
}

/// Btrfs pre-transaction snapshot & rollback plan accompanying a package transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtrfsSnapshotPlan {
    pub snapshot_path: String,
    pub create_argv: Vec<String>,
    pub rollback_hint: String,
}

impl BtrfsSnapshotPlan {
    /// Generates a deterministic read-only Btrfs snapshot command for a root subvolume.
    pub fn for_transaction(root_mount: &str, snapshot_dir: &str, tag: &str) -> Self {
        let sanitized: String = tag
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let snapshot_path = format!(
            "{}/furryties-pkg-{}",
            snapshot_dir.trim_end_matches('/'),
            sanitized
        );
        Self {
            create_argv: vec![
                "btrfs".into(),
                "subvolume".into(),
                "snapshot".into(),
                "-r".into(),
                root_mount.into(),
                snapshot_path.clone(),
            ],
            rollback_hint: format!(
                "btrfs subvolume snapshot {} {}-restore",
                snapshot_path,
                root_mount.trim_end_matches('/')
            ),
            snapshot_path,
        }
    }
}

/// Resolved wave-ordered installation transaction plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallPlan {
    /// Packages grouped into topological execution waves (wave 0 has zero pending deps).
    pub waves: Vec<Vec<String>>,
    /// Linearized topological install order.
    pub ordered_packages: Vec<String>,
    pub total_download_bytes: u64,
    pub total_installed_bytes: u64,
    pub snapshot: Option<BtrfsSnapshotPlan>,
}

/// Resolved safe removal plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalPlan {
    /// Reverse-topological removal order (dependents removed before their dependencies).
    pub ordered_removals: Vec<String>,
    pub reclaimed_bytes: u64,
    pub snapshot: Option<BtrfsSnapshotPlan>,
}

/// Repository & installed-state dependency DAG planner.
#[derive(Debug, Clone, Default)]
pub struct PackageDagPlanner {
    pub repo: BTreeMap<String, DagPackageMeta>,
    pub installed: BTreeMap<String, DagPackageMeta>,
}

impl PackageDagPlanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_repo_package(&mut self, pkg: DagPackageMeta) {
        self.repo.insert(pkg.name.clone(), pkg);
    }

    pub fn add_installed_package(&mut self, pkg: DagPackageMeta) {
        self.installed.insert(pkg.name.clone(), pkg);
    }

    /// Resolves transitive dependencies, checks conflicts, performs Kahn's topological sort
    /// into execution waves, and optionally attaches a Btrfs pre-upgrade snapshot plan.
    pub fn plan_install(
        &self,
        targets: &[&str],
        snapshot_tag: Option<&str>,
    ) -> Result<InstallPlan, DagPlanError> {
        let mut selected: BTreeMap<String, &DagPackageMeta> = BTreeMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        for &target in targets {
            let constraint = DepConstraint::parse(target);
            let resolved = self.resolve_provider(&constraint).ok_or_else(|| {
                DagPlanError::UnresolvedDependency {
                    requested_by: "<user>".into(),
                    constraint: target.to_string(),
                }
            })?;
            if selected.insert(resolved.name.clone(), resolved).is_none() {
                queue.push_back(resolved.name.clone());
            }
        }

        // Expand transitive dependency closure.
        while let Some(pkg_name) = queue.pop_front() {
            let pkg = selected[&pkg_name];
            for dep_raw in &pkg.depends {
                let dep = DepConstraint::parse(dep_raw);
                if self.is_satisfied_by_installed(&dep) {
                    continue;
                }
                let provider = self.resolve_provider(&dep).ok_or_else(|| {
                    DagPlanError::UnresolvedDependency {
                        requested_by: pkg_name.clone(),
                        constraint: dep_raw.clone(),
                    }
                })?;
                if selected.insert(provider.name.clone(), provider).is_none() {
                    queue.push_back(provider.name.clone());
                }
            }
        }

        // Conflict verification among selected packages and installed packages.
        self.check_conflicts(&selected)?;

        // Build DAG edges (dep -> dependent) among selected packages only.
        let mut indegree: BTreeMap<String, usize> =
            selected.keys().map(|k| (k.clone(), 0)).collect();
        let mut outgoing: HashMap<String, Vec<String>> = HashMap::new();

        for (pkg_name, pkg) in &selected {
            let mut unique_deps = BTreeSet::new();
            for dep_raw in &pkg.depends {
                let dep = DepConstraint::parse(dep_raw);
                if let Some(prov) = self.resolve_selected_provider(&dep, &selected) {
                    if prov != pkg_name.as_str() {
                        unique_deps.insert(prov.to_string());
                    }
                }
            }
            for dep_name in unique_deps {
                outgoing
                    .entry(dep_name)
                    .or_default()
                    .push(pkg_name.clone());
                if let Some(deg) = indegree.get_mut(pkg_name) {
                    *deg += 1;
                }
            }
        }

        // Kahn's wave-grouped topological sort.
        let mut waves: Vec<Vec<String>> = Vec::new();
        let mut ordered = Vec::with_capacity(selected.len());
        let mut ready: Vec<String> = indegree
            .iter()
            .filter_map(|(k, &deg)| (deg == 0).then(|| k.clone()))
            .collect();
        ready.sort();

        while !ready.is_empty() {
            let current_wave = std::mem::take(&mut ready);
            let mut next_ready = Vec::new();
            for node in &current_wave {
                ordered.push(node.clone());
                if let Some(dependents) = outgoing.get(node) {
                    for dependent in dependents {
                        if let Some(deg) = indegree.get_mut(dependent) {
                            *deg -= 1;
                            if *deg == 0 {
                                next_ready.push(dependent.clone());
                            }
                        }
                    }
                }
            }
            waves.push(current_wave);
            next_ready.sort();
            ready = next_ready;
        }

        if ordered.len() < selected.len() {
            let cycle_nodes: Vec<String> = indegree
                .into_iter()
                .filter_map(|(k, deg)| (deg > 0).then_some(k))
                .collect();
            return Err(DagPlanError::CyclicDependencies { cycle_nodes });
        }

        let total_download_bytes = selected.values().map(|p| p.download_bytes).sum();
        let total_installed_bytes = selected.values().map(|p| p.installed_bytes).sum();
        let snapshot = snapshot_tag
            .map(|tag| BtrfsSnapshotPlan::for_transaction("/", "/.snapshots", tag));

        Ok(InstallPlan {
            waves,
            ordered_packages: ordered,
            total_download_bytes,
            total_installed_bytes,
            snapshot,
        })
    }

    /// Computes a safe removal order for `targets`, failing if any non-target installed
    /// package depends on a target unless `cascade` is enabled.
    pub fn plan_remove(
        &self,
        targets: &[&str],
        cascade: bool,
        snapshot_tag: Option<&str>,
    ) -> Result<RemovalPlan, DagPlanError> {
        let mut to_remove: BTreeSet<String> = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        for &t in targets {
            if self.installed.contains_key(t) && to_remove.insert(t.to_string()) {
                queue.push_back(t.to_string());
            }
        }

        // Reverse-dependency lookup among installed packages.
        let mut rev_deps: HashMap<String, Vec<String>> = HashMap::new();
        for pkg in self.installed.values() {
            for dep_raw in &pkg.depends {
                let dep = DepConstraint::parse(dep_raw);
                for candidate in self.installed.values() {
                    if candidate.name != pkg.name && self.pkg_satisfies(candidate, &dep) {
                        rev_deps
                            .entry(candidate.name.clone())
                            .or_default()
                            .push(pkg.name.clone());
                    }
                }
            }
        }

        while let Some(cur) = queue.pop_front() {
            if let Some(dependents) = rev_deps.get(&cur) {
                let blocking: Vec<String> = dependents
                    .iter()
                    .filter(|d| !to_remove.contains(*d))
                    .cloned()
                    .collect();
                if !blocking.is_empty() {
                    if cascade {
                        for dep_pkg in blocking {
                            if to_remove.insert(dep_pkg.clone()) {
                                queue.push_back(dep_pkg);
                            }
                        }
                    } else {
                        return Err(DagPlanError::ProtectedDependents {
                            target: cur,
                            required_by: blocking,
                        });
                    }
                }
            }
        }

        // Topological sort where dependents are removed BEFORE their dependencies.
        let mut indegree: BTreeMap<String, usize> =
            to_remove.iter().map(|k| (k.clone(), 0)).collect();
        let mut outgoing: HashMap<String, Vec<String>> = HashMap::new();

        for pkg_name in &to_remove {
            if let Some(dependents) = rev_deps.get(pkg_name) {
                for dep_pkg in dependents {
                    if to_remove.contains(dep_pkg) {
                        outgoing
                            .entry(dep_pkg.clone())
                            .or_default()
                            .push(pkg_name.clone());
                        if let Some(d) = indegree.get_mut(pkg_name) {
                            *d += 1;
                        }
                    }
                }
            }
        }

        let mut ordered = Vec::with_capacity(to_remove.len());
        let mut ready: VecDeque<String> = indegree
            .iter()
            .filter_map(|(k, &d)| (d == 0).then(|| k.clone()))
            .collect();
        let mut seen = HashSet::new();

        while let Some(node) = ready.pop_front() {
            if !seen.insert(node.clone()) {
                continue;
            }
            ordered.push(node.clone());
            if let Some(nexts) = outgoing.get(&node) {
                for next in nexts {
                    if let Some(d) = indegree.get_mut(next) {
                        *d -= 1;
                        if *d == 0 {
                            ready.push_back(next.clone());
                        }
                    }
                }
            }
        }

        // Append any remaining cyclic removal members deterministically.
        for pkg_name in &to_remove {
            if !seen.contains(pkg_name) {
                ordered.push(pkg_name.clone());
            }
        }

        let reclaimed_bytes = ordered
            .iter()
            .filter_map(|name| self.installed.get(name))
            .map(|p| p.installed_bytes)
            .sum();
        let snapshot = snapshot_tag
            .map(|tag| BtrfsSnapshotPlan::for_transaction("/", "/.snapshots", tag));

        Ok(RemovalPlan {
            ordered_removals: ordered,
            reclaimed_bytes,
            snapshot,
        })
    }

    fn resolve_provider(&self, dep: &DepConstraint) -> Option<&DagPackageMeta> {
        if let Some(exact) = self.repo.get(&dep.name) {
            if dep.is_satisfied_by(&exact.version) {
                return Some(exact);
            }
        }
        self.repo
            .values()
            .find(|pkg| self.pkg_satisfies(pkg, dep))
    }

    fn resolve_selected_provider<'a>(
        &self,
        dep: &DepConstraint,
        selected: &BTreeMap<String, &'a DagPackageMeta>,
    ) -> Option<&'a str> {
        if let Some(&exact) = selected.get(&dep.name) {
            if dep.is_satisfied_by(&exact.version) {
                return Some(exact.name.as_str());
            }
        }
        selected
            .values()
            .copied()
            .find(|pkg| self.pkg_satisfies(pkg, dep))
            .map(|pkg| pkg.name.as_str())
    }

    fn is_satisfied_by_installed(&self, dep: &DepConstraint) -> bool {
        self.installed
            .values()
            .any(|pkg| self.pkg_satisfies(pkg, dep))
    }

    fn pkg_satisfies(&self, pkg: &DagPackageMeta, dep: &DepConstraint) -> bool {
        if pkg.name == dep.name && dep.is_satisfied_by(&pkg.version) {
            return true;
        }
        for prov_raw in &pkg.provides {
            let prov = DepConstraint::parse(prov_raw);
            if prov.name == dep.name {
                let ver = prov.version.as_deref().unwrap_or(&pkg.version);
                if dep.is_satisfied_by(ver) {
                    return true;
                }
            }
        }
        false
    }

    fn check_conflicts(
        &self,
        selected: &BTreeMap<String, &DagPackageMeta>,
    ) -> Result<(), DagPlanError> {
        for pkg in selected.values() {
            for conf_raw in &pkg.conflicts {
                let conf = DepConstraint::parse(conf_raw);
                for other in selected.values() {
                    if other.name != pkg.name && self.pkg_satisfies(other, &conf) {
                        return Err(DagPlanError::ConflictDetected {
                            package_a: pkg.name.clone(),
                            package_b: other.name.clone(),
                            reason: conf_raw.clone(),
                        });
                    }
                }
                for inst in self.installed.values() {
                    if inst.name != pkg.name
                        && !selected.contains_key(&inst.name)
                        && self.pkg_satisfies(inst, &conf)
                    {
                        return Err(DagPlanError::ConflictDetected {
                            package_a: pkg.name.clone(),
                            package_b: inst.name.clone(),
                            reason: format!("conflicts with installed {}", conf_raw),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, version: &str, depends: &[&str], provides: &[&str], conflicts: &[&str]) -> DagPackageMeta {
        DagPackageMeta {
            name: name.into(),
            version: version.into(),
            download_bytes: 1024,
            installed_bytes: 4096,
            depends: depends.iter().map(|s| (*s).into()).collect(),
            provides: provides.iter().map(|s| (*s).into()).collect(),
            conflicts: conflicts.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn kahn_waves_virtual_provides_and_btrfs_snapshot() {
        let mut planner = PackageDagPlanner::new();
        planner.add_repo_package(pkg("libdrm", "2.4.123-1", &[], &[], &[]));
        planner.add_repo_package(pkg("mesa", "1:24.3.0-1", &["libdrm>=2.4.120"], &["opengl-driver=4.6"], &[]));
        planner.add_repo_package(pkg("furryties-compositor", "1.0.0-1", &["opengl-driver>=4.5"], &[], &[]));

        let plan = planner
            .plan_install(&["furryties-compositor"], Some("2026-11-30-upgrade"))
            .expect("should resolve cleanly");

        assert_eq!(plan.ordered_packages, vec!["libdrm", "mesa", "furryties-compositor"]);
        assert_eq!(plan.waves.len(), 3);
        let snap = plan.snapshot.expect("snapshot expected");
        assert!(snap.snapshot_path.ends_with("furryties-pkg-2026-11-30-upgrade"));
        assert_eq!(snap.create_argv[0], "btrfs");
    }

    #[test]
    fn detects_conflicts_cycles_and_protected_removals() {
        let mut planner = PackageDagPlanner::new();
        planner.add_repo_package(pkg("pipewire-jack", "1.2.6-1", &[], &["jack"], &["jack2"]));
        planner.add_repo_package(pkg("jack2", "1.9.22-1", &[], &["jack"], &["pipewire-jack"]));
        let err = planner
            .plan_install(&["pipewire-jack", "jack2"], None)
            .unwrap_err();
        assert!(matches!(err, DagPlanError::ConflictDetected { .. }));

        planner.add_repo_package(pkg("cyc-a", "1.0-1", &["cyc-b"], &[], &[]));
        planner.add_repo_package(pkg("cyc-b", "1.0-1", &["cyc-a"], &[], &[]));
        let cyc = planner.plan_install(&["cyc-a"], None).unwrap_err();
        assert!(matches!(cyc, DagPlanError::CyclicDependencies { .. }));

        planner.add_installed_package(pkg("libfoo", "1.0-1", &[], &[], &[]));
        planner.add_installed_package(pkg("app-bar", "1.0-1", &["libfoo"], &[], &[]));
        let blocked = planner.plan_remove(&["libfoo"], false, None).unwrap_err();
        assert!(matches!(blocked, DagPlanError::ProtectedDependents { .. }));

        let cascaded = planner
            .plan_remove(&["libfoo"], true, None)
            .expect("cascade removal should succeed");
        assert_eq!(cascaded.ordered_removals, vec!["app-bar", "libfoo"]);
    }
}
