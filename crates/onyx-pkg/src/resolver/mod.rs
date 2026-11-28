//! Dependency graph, topological ordering, orphan detection, and SAT-like conflict solver.

pub mod graph;
pub mod sat;

pub use graph::{find_orphans, DependencyGraph};
pub use sat::{solve_install, solve_remove, SolvedTransaction, SolverError};
