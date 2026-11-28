//! Exact Arch Linux `alpm_pkg_vercmp` version comparison algorithm and
//! dependency version constraint (`=`, `>=`, `<=`, `>`, `<`) parser/evaluator.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Parsed Arch Linux version tuple `(epoch, pkgver, pkgrel)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlpmVersion {
    pub epoch: u64,
    pub pkgver: String,
    pub pkgrel: Option<String>,
}

impl AlpmVersion {
    pub fn parse(raw: &str) -> Self {
        let s = raw.trim();
        let (epoch, rest) = if let Some((ep, r)) = s.split_once(':') {
            if !ep.is_empty() && ep.bytes().all(|b| b.is_ascii_digit()) {
                (ep.parse::<u64>().unwrap_or(0), r)
            } else {
                (0, s)
            }
        } else {
            (0, s)
        };

        let (pkgver, pkgrel) = if let Some((v, rel)) = rest.rsplit_once('-') {
            (v.to_string(), Some(rel.to_string()))
        } else {
            (rest.to_string(), None)
        };

        Self {
            epoch,
            pkgver,
            pkgrel,
        }
    }
}

/// Exact Arch Linux `alpm_pkg_vercmp` comparison between two version strings.
pub fn vercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let va = AlpmVersion::parse(a);
    let vb = AlpmVersion::parse(b);

    match va.epoch.cmp(&vb.epoch) {
        Ordering::Equal => {}
        ord => return ord,
    }

    match rpmvercmp(&va.pkgver, &vb.pkgver) {
        Ordering::Equal => {}
        ord => return ord,
    }

    match (&va.pkgrel, &vb.pkgrel) {
        (Some(ra), Some(rb)) => rpmvercmp(ra, rb),
        // In ALPM, if either side omits pkgrel, equal pkgver is considered Equal
        _ => Ordering::Equal,
    }
}

/// Core `rpmvercmp` segment-by-segment comparison used by libalpm.
pub fn rpmvercmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut ia = 0usize;
    let mut ib = 0usize;

    while ia < ab.len() && ib < bb.len() {
        let start_a = ia;
        let start_b = ib;
        while ia < ab.len() && !ab[ia].is_ascii_alphanumeric() {
            ia += 1;
        }
        while ib < bb.len() && !bb[ib].is_ascii_alphanumeric() {
            ib += 1;
        }
        let sep_a = ia - start_a;
        let sep_b = ib - start_b;

        if (ia < ab.len() || ib < bb.len()) && sep_a != sep_b {
            // Different separator runs when both aren't finished: shorter separator loses if one ended
            if ia == ab.len() {
                return Ordering::Less;
            }
            if ib == bb.len() {
                return Ordering::Greater;
            }
        }

        if ia >= ab.len() || ib >= bb.len() {
            break;
        }

        let is_num_a = ab[ia].is_ascii_digit();
        let is_num_b = bb[ib].is_ascii_digit();

        let seg_a_start = ia;
        while ia < ab.len() && ab[ia].is_ascii_digit() == is_num_a && ab[ia].is_ascii_alphanumeric() {
            ia += 1;
        }
        let seg_b_start = ib;
        while ib < bb.len() && bb[ib].is_ascii_digit() == is_num_b && bb[ib].is_ascii_alphanumeric() {
            ib += 1;
        }

        // Numeric segments always sort newer than alphabetic segments in ALPM
        if is_num_a != is_num_b {
            return if is_num_a {
                Ordering::Greater
            } else {
                Ordering::Less
            };
        }

        let sa = &a[seg_a_start..ia];
        let sb = &b[seg_b_start..ib];

        if is_num_a {
            let ta = sa.trim_start_matches('0');
            let tb = sb.trim_start_matches('0');
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => {}
                ord => return ord,
            }
        } else {
            match sa.cmp(sb) {
                Ordering::Equal => {}
                ord => return ord,
            }
        }
    }

    if ia == ab.len() && ib == bb.len() {
        return Ordering::Equal;
    }

    // Remaining suffix: alphabetic pre-release suffix (e.g. `1.0a` < `1.0`) sorts LESS than empty!
    if ia == ab.len() {
        if bb[ib].is_ascii_alphabetic() {
            Ordering::Greater
        } else {
            Ordering::Less
        }
    } else if ab[ia].is_ascii_alphabetic() {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

/// Dependency version comparator operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VersionOp {
    Eq,
    Ge,
    Le,
    Gt,
    Lt,
}

/// Parsed dependency constraint (e.g., `glibc>=2.39`, `wayland=1.23.0-1`, `mesa`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependSpec {
    pub name: String,
    pub constraint: Option<(VersionOp, String)>,
}

impl DependSpec {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        // Strip optional description after `: ` for optdepends while preserving epoch `1:24.2`
        let head = trimmed
            .split_once(": ")
            .map(|(h, _)| h)
            .unwrap_or(trimmed)
            .trim();

        for (op_str, op) in [
            (">=", VersionOp::Ge),
            ("<=", VersionOp::Le),
            ("=", VersionOp::Eq),
            (">", VersionOp::Gt),
            ("<", VersionOp::Lt),
        ] {
            if let Some((name, ver)) = head.split_once(op_str) {
                return Self {
                    name: name.trim().to_string(),
                    constraint: Some((op, ver.trim().to_string())),
                };
            }
        }
        Self {
            name: head.to_string(),
            constraint: None,
        }
    }

    /// Returns whether `candidate_version` satisfies this dependency constraint.
    pub fn satisfied_by(&self, candidate_version: &str) -> bool {
        let Some((op, ref req)) = self.constraint else {
            return true;
        };
        let ord = vercmp(candidate_version, req);
        match op {
            VersionOp::Eq => ord == Ordering::Equal,
            VersionOp::Ge => ord != Ordering::Less,
            VersionOp::Le => ord != Ordering::Greater,
            VersionOp::Gt => ord == Ordering::Greater,
            VersionOp::Lt => ord == Ordering::Less,
        }
    }
}
