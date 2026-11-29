//! Arch User Repository (AUR) RPC v5 client and PKGBUILD static security auditor.

pub mod pkgbuild;
pub mod rpc;

pub use pkgbuild::{audit_pkgbuild, AuditFinding, AuditSeverity, PkgbuildAuditReport};
pub use rpc::{
    build_aur_info_path, build_aur_search_path, fetch_aur_http, parse_and_rank_aur_json,
    AurPackageInfo, AurRpcResponse,
};
