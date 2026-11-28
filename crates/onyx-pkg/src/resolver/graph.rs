//! Directed package dependency DAG with virtual `provides` resolution,
//! Kahn topological install ordering, cycle detection, reverse deps, and orphan finder.

use crate::alpm::{AlpmPackage, DependSpec, InstallReason, PackageDatabase};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Indexed dependency graph across a set of ALPM packages.
#[derive(Debug, Clone, Default)]
pub struct DependencyGraph {
    /// `pkg -> direct dependency package names`
    pub forward: BTreeMap<String, BTreeSet<String>>,
    /// `pkg -> packages that directly depend on pkg`
    pub reverse: BTreeMap<String, BTreeSet<String>>,
    /// `virtual_name -> concrete provider package names`
    pub providers: BTreeMap<String, Vec<String>>,
}

impl DependencyGraph {
    /// Builds a dependency graph over `packages` (indexed by name).
    pub fn build(packages: &BTreeMap<String, AlpmPackage>) -> Self {
        let mut providers: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, pkg) in packages {
            providers.entry(name.clone()).or_default().push(name.clone());
            for prov in &pkg.provides {
                let spec = DependSpec::parse(prov);
                providers.entry(spec.name).or_default().push(name.clone());
            }
        }
        for list in providers.values_mut() {
            list.sort();
            list.dedup();
        }

        let mut forward: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for (name, pkg) in packages {
            let fwd = forward.entry(name.clone()).or_default();
            reverse.entry(name.clone()).or_default();

            for raw_dep in &pkg.depends {
                let spec = DependSpec::parse(raw_dep);
                if let Some(resolved) = Self::pick_provider(&spec, packages, &providers) {
                    if resolved != *name {
                        fwd.insert(resolved.clone());
                        reverse.entry(resolved).or_default().insert(name.clone());
                    }
                }
            }
        }

        Self {
            forward,
            reverse,
            providers,
        }
    }

    fn pick_provider(
        spec: &DependSpec,
        packages: &BTreeMap<String, AlpmPackage>,
        providers: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        if let Some(exact) = packages.get(&spec.name) {
            if spec.satisfied_by(&exact.version) {
                return Some(exact.name.clone());
            }
        }
        let candidates = providers.get(&spec.name)?;
        for cand_name in candidates {
            if let Some(cand) = packages.get(cand_name) {
                if spec.satisfied_by(&cand.version) {
                    return Some(cand_name.clone());
                }
                // Check versioned provides entry `foo=1.2`
                for prov in &cand.provides {
                    let ps = DependSpec::parse(prov);
                    if ps.name == spec.name {
                        let prov_ver = ps
                            .constraint
                            .as_ref()
                            .map(|(_, v)| v.as_str())
                            .unwrap_or(&cand.version);
                        if spec.satisfied_by(prov_ver) {
                            return Some(cand_name.clone());
                        }
                    }
                }
            }
        }
        None
    }

    /// Computes topological install order (dependencies installed BEFORE dependents)
    /// for the subset `nodes`, also returning any cycle members if a circular dependency exists.
    pub fn topological_install_order(&self, nodes: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
        let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
        let mut dependents_in_subset: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for n in nodes {
            in_degree.insert(n.clone(), 0);
            dependents_in_subset.insert(n.clone(), Vec::new());
        }

        for n in nodes {
            if let Some(deps) = self.forward.get(n) {
                for dep in deps {
                    if nodes.contains(dep) {
                        *in_degree.entry(n.clone()).or_insert(0) += 1;
                        dependents_in_subset
                            .entry(dep.clone())
                            .or_default()
                            .push(n.clone());
                    }
                }
            }
        }

        let mut ready: VecDeque<String> = in_degree
            .iter()
            .filter_map(|(k, &deg)| if deg == 0 { Some(k.clone()) } else { None })
            .collect();
        let mut ordered = Vec::with_capacity(nodes.len());

        while let Some(cur) = ready.pop_front() {
            ordered.push(cur.clone());
            if let Some(kids) = dependents_in_subset.get(&cur) {
                for kid in kids {
                    if let Some(deg) = in_degree.get_mut(kid) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            ready.push_back(kid.clone());
                        }
                    }
                }
            }
        }

        let cycle_members: Vec<String> = in_degree
            .into_iter()
            .filter_map(|(k, deg)| if deg > 0 { Some(k) } else { None })
            .collect();

        (ordered, cycle_members)
    }

    /// Returns all transitive dependencies required by `roots`.
    pub fn transitive_deps(&self, roots: &[String]) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut queue: VecDeque<String> = roots.iter().cloned().collect();
        while let Some(cur) = queue.pop_front() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(deps) = self.forward.get(&cur) {
                for d in deps {
                    if !visited.contains(d) {
                        queue.push_back(d.clone());
                    }
                }
            }
        }
        visited
    }

    /// Returns direct reverse dependents of `pkg_name`.
    pub fn required_by(&self, pkg_name: &str) -> Vec<String> {
        self.reverse
            .get(pkg_name)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Finds orphan packages in `db.local` (`reason == Dependency` with zero installed reverse dependents).
pub fn find_orphans(db: &PackageDatabase) -> Vec<AlpmPackage> {
    let graph = DependencyGraph::build(&db.local);
    let mut orphans = Vec::new();
    for (name, pkg) in &db.local {
        if pkg.reason == InstallReason::Dependency && graph.required_by(name).is_empty() {
            orphans.push(pkg.clone());
        }
    }
    orphans.sort_by(|a, b| b.installed_size.cmp(&a.installed_size).then_with(|| a.name.cmp(&b.name)));
    orphans
}
