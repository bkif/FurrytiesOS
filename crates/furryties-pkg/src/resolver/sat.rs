//! Conflict, provider, and version-constraint transaction solver for ALPM installs & removals.

use crate::alpm::{AlpmPackage, DependSpec, PackageDatabase};
use crate::resolver::graph::DependencyGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use thiserror::Error;

/// Constraint failure detected during dry-run transaction solving.
#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverError {
    #[error("package not found in sync or local database: '{0}'")]
    PackageNotFound(String),
    #[error("unsatisfied dependency '{dependency}' required by '{required_by}'")]
    UnsatisfiedDependency {
        required_by: String,
        dependency: String,
    },
    #[error("package conflict: '{package}' conflicts with '{conflicts_with}'")]
    ConflictDetected {
        package: String,
        conflicts_with: String,
    },
    #[error("removing '{target}' would break installed dependent(s): {dependents:?}")]
    BrokenReverseDependency {
        target: String,
        dependents: Vec<String>,
    },
}

/// Computed transaction resolution plan ready for confirmation or execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolvedTransaction {
    pub install_order: Vec<String>,
    pub remove_order: Vec<String>,
    pub dependency_cycles: Vec<String>,
    pub download_bytes: u64,
    pub net_install_delta_bytes: i64,
    pub conflicts_to_replace: Vec<(String, String)>,
}

/// Solves an install/upgrade transaction for `requested` package names against `db`.
pub fn solve_install(
    db: &PackageDatabase,
    requested: &[String],
) -> Result<SolvedTransaction, SolverError> {
    // Build combined universe (sync takes precedence over local for upgrades)
    let mut universe: BTreeMap<String, AlpmPackage> = db.local.clone();
    for (k, v) in &db.sync {
        universe.insert(k.clone(), v.clone());
    }

    let mut providers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, pkg) in &universe {
        providers.entry(name.clone()).or_default().push(name.clone());
        for prov in &pkg.provides {
            let spec = DependSpec::parse(prov);
            providers.entry(spec.name).or_default().push(name.clone());
        }
    }

    // BFS transitive dependency closure
    let mut selected: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();

    for req in requested {
        let spec = DependSpec::parse(req);
        let target = resolve_spec(&spec, &universe, &providers)
            .ok_or_else(|| SolverError::PackageNotFound(req.clone()))?;
        if selected.insert(target.clone()) {
            queue.push_back(target);
        }
    }

    while let Some(pkg_name) = queue.pop_front() {
        let pkg = universe
            .get(&pkg_name)
            .ok_or_else(|| SolverError::PackageNotFound(pkg_name.clone()))?;
        for dep_raw in &pkg.depends {
            let spec = DependSpec::parse(dep_raw);
            let resolved = resolve_spec(&spec, &universe, &providers).ok_or_else(|| {
                SolverError::UnsatisfiedDependency {
                    required_by: pkg_name.clone(),
                    dependency: dep_raw.clone(),
                }
            })?;
            // Only pull into install set if not already satisfied locally at matching version
            let already_ok_local = db
                .local
                .get(&resolved)
                .map(|inst| spec.satisfied_by(&inst.version))
                .unwrap_or(false);
            if !already_ok_local && selected.insert(resolved.clone()) {
                queue.push_back(resolved);
            }
        }
    }

    // Conflict check against both newly selected packages and currently installed packages
    let mut active_names: BTreeSet<String> = db.local.keys().cloned().collect();
    active_names.extend(selected.iter().cloned());

    let mut conflicts_to_replace = Vec::new();
    for pkg_name in &selected {
        if let Some(pkg) = universe.get(pkg_name) {
            for conf_raw in &pkg.conflicts {
                let cspec = DependSpec::parse(conf_raw);
                for other_name in &active_names {
                    if other_name == pkg_name {
                        continue;
                    }
                    if let Some(other_pkg) = universe.get(other_name) {
                        let matches_name = other_pkg.name == cspec.name
                            || other_pkg
                                .provides
                                .iter()
                                .any(|p| DependSpec::parse(p).name == cspec.name);
                        if matches_name && cspec.satisfied_by(&other_pkg.version) {
                            if pkg.replaces.iter().any(|r| DependSpec::parse(r).name == other_pkg.name) {
                                conflicts_to_replace.push((pkg_name.clone(), other_name.clone()));
                            } else {
                                return Err(SolverError::ConflictDetected {
                                    package: pkg_name.clone(),
                                    conflicts_with: other_name.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let graph = DependencyGraph::build(&universe);
    let (mut install_order, dependency_cycles) = graph.topological_install_order(&selected);
    // Append cycle members deterministically so callers still see every package in the set
    install_order.extend(dependency_cycles.iter().cloned());

    let mut download_bytes = 0u64;
    let mut net_delta = 0i64;
    for name in &install_order {
        if let Some(new_pkg) = universe.get(name) {
            download_bytes = download_bytes.saturating_add(new_pkg.compressed_size);
            let old_size = db
                .local
                .get(name)
                .map(|p| p.installed_size as i64)
                .unwrap_or(0);
            net_delta += new_pkg.installed_size as i64 - old_size;
        }
    }

    Ok(SolvedTransaction {
        install_order,
        remove_order: conflicts_to_replace.iter().map(|(_, old)| old.clone()).collect(),
        dependency_cycles,
        download_bytes,
        net_install_delta_bytes: net_delta,
        conflicts_to_replace,
    })
}

/// Solves a package removal transaction ensuring no remaining installed package breaks.
pub fn solve_remove(
    db: &PackageDatabase,
    targets: &[String],
    cascade: bool,
) -> Result<SolvedTransaction, SolverError> {
    for t in targets {
        if !db.local.contains_key(t) {
            return Err(SolverError::PackageNotFound(t.clone()));
        }
    }

    let graph = DependencyGraph::build(&db.local);
    let mut to_remove: BTreeSet<String> = targets.iter().cloned().collect();

    if cascade {
        let mut queue: VecDeque<String> = targets.iter().cloned().collect();
        while let Some(cur) = queue.pop_front() {
            for rdep in graph.required_by(&cur) {
                if to_remove.insert(rdep.clone()) {
                    queue.push_back(rdep);
                }
            }
        }
    } else {
        for t in &to_remove {
            let remaining_rdeps: Vec<String> = graph
                .required_by(t)
                .into_iter()
                .filter(|r| !to_remove.contains(r))
                .collect();
            if !remaining_rdeps.is_empty() {
                return Err(SolverError::BrokenReverseDependency {
                    target: t.clone(),
                    dependents: remaining_rdeps,
                });
            }
        }
    }

    // Remove dependents BEFORE dependencies (reverse of topological install order)
    let (mut order, cycles) = graph.topological_install_order(&to_remove);
    order.extend(cycles.iter().cloned());
    order.reverse();

    let net_delta: i64 = order
        .iter()
        .filter_map(|n| db.local.get(n))
        .map(|p| -(p.installed_size as i64))
        .sum();

    Ok(SolvedTransaction {
        install_order: Vec::new(),
        remove_order: order,
        dependency_cycles: cycles,
        download_bytes: 0,
        net_install_delta_bytes: net_delta,
        conflicts_to_replace: Vec::new(),
    })
}

fn resolve_spec(
    spec: &DependSpec,
    universe: &BTreeMap<String, AlpmPackage>,
    providers: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    if let Some(exact) = universe.get(&spec.name) {
        if spec.satisfied_by(&exact.version) {
            return Some(exact.name.clone());
        }
    }
    let cands = providers.get(&spec.name)?;
    for cand in cands {
        if let Some(pkg) = universe.get(cand) {
            if spec.satisfied_by(&pkg.version) {
                return Some(cand.clone());
            }
            for prov in &pkg.provides {
                let ps = DependSpec::parse(prov);
                if ps.name == spec.name {
                    let pv = ps
                        .constraint
                        .as_ref()
                        .map(|(_, v)| v.as_str())
                        .unwrap_or(&pkg.version);
                    if spec.satisfied_by(pv) {
                        return Some(cand.clone());
                    }
                }
            }
        }
    }
    None
}
