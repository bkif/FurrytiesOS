//! Arch Linux ALPM database parser and exact `alpm_pkg_vercmp` engine.

pub mod db_parser;
pub mod package;
pub mod version;

pub use db_parser::{parse_desc_text, PackageDatabase};
pub use package::{format_bytes, AlpmPackage, InstallReason, UpdateCandidate};
pub use version::{rpmvercmp, vercmp, AlpmVersion, DependSpec, VersionOp};
