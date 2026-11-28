//! Static security auditor for Arch Linux `PKGBUILD` scripts.
//!
//! Parses metadata (`pkgname`, `pkgver`, `source`, `sha256sums`) and flags supply-chain
//! risks such as piped remote shells (`curl|sh`), base64/eval obfuscation, destructive
//! `rm -rf /`, `SKIP` checksums on remote HTTP/HTTPS archives, and privilege escalation.

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Risk severity assigned to a PKGBUILD audit finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    Info,
    Medium,
    High,
    Critical,
}

impl AuditSeverity {
    pub fn weight(self) -> u32 {
        match self {
            Self::Info => 5,
            Self::Medium => 15,
            Self::High => 35,
            Self::Critical => 60,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }
}

/// Single static security finding inside a `PKGBUILD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditFinding {
    pub rule_id: String,
    pub severity: AuditSeverity,
    pub line: usize,
    pub snippet: String,
    pub rationale: String,
}

/// Extracted `PKGBUILD` metadata and complete static security audit report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PkgbuildAuditReport {
    pub pkgname: Option<String>,
    pub pkgver: Option<String>,
    pub sources: Vec<String>,
    pub has_strong_checksums: bool,
    pub findings: Vec<AuditFinding>,
    pub risk_score: u32,
    pub safe_to_auto_build: bool,
}

/// Audits raw `PKGBUILD` source text for supply-chain and destructive script patterns.
pub fn audit_pkgbuild(content: &str) -> PkgbuildAuditReport {
    let mut pkgname = None;
    let mut pkgver = None;
    let mut sources = Vec::new();
    let mut has_strong_checksums = false;
    let mut has_skip_checksum = false;
    let mut findings = Vec::new();

    let rules: Vec<(&str, AuditSeverity, Regex, &str)> = vec![
        (
            "remote-pipe-shell",
            AuditSeverity::Critical,
            Regex::new(r"(?i)(curl|wget)\b[^|\n]*\|\s*(ba|z|da|k)?sh\b").unwrap(),
            "Downloads and directly executes remote code via shell pipe.",
        ),
        (
            "obfuscated-base64-eval",
            AuditSeverity::Critical,
            Regex::new(r"(?i)(base64\s+(-d|--decode)[^;\n]*\|\s*(sh|bash|eval)|eval\s+\$\()").unwrap(),
            "Obfuscated payload decoding or dynamic eval execution detected.",
        ),
        (
            "destructive-rm-root",
            AuditSeverity::Critical,
            Regex::new(r"rm\s+-[a-zA-Z]*r[a-zA-Z]*f[a-zA-Z]*\s+(/($|\s)|/etc|/usr|/home)").unwrap(),
            "Potentially destructive recursive delete targeting host system paths.",
        ),
        (
            "sensitive-host-access",
            AuditSeverity::High,
            Regex::new(r"(/etc/sudoers|/etc/shadow|~/.ssh|\$HOME/\.ssh|/root/)").unwrap(),
            "References sensitive credential or privilege-escalation paths outside $pkgdir.",
        ),
        (
            "world-writable-chmod",
            AuditSeverity::Medium,
            Regex::new(r"chmod\s+(-R\s+)?(0?777|a\+rwx)\b").unwrap(),
            "Grants world-writable 0777 permissions inside package or system files.",
        ),
        (
            "sudo-inside-pkgbuild",
            AuditSeverity::High,
            Regex::new(r"(^|[;&|\s])sudo\s+").unwrap(),
            "PKGBUILD invokes sudo directly instead of using makepkg fakeroot ($pkgdir).",
        ),
        (
            "insecure-http-source",
            AuditSeverity::Medium,
            Regex::new(r#"['"]?http://[^\s'")]+"#).unwrap(),
            "Uses unencrypted HTTP URL susceptible to MitM tampering.",
        ),
    ];

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if let Some(v) = trimmed.strip_prefix("pkgname=") {
            pkgname = Some(strip_quotes(v));
        } else if let Some(v) = trimmed.strip_prefix("pkgver=") {
            pkgver = Some(strip_quotes(v));
        } else if trimmed.starts_with("sha256sums=")
            || trimmed.starts_with("sha512sums=")
            || trimmed.starts_with("b2sums=")
        {
            has_strong_checksums = true;
            if trimmed.contains("SKIP") {
                has_skip_checksum = true;
            }
        } else if trimmed.starts_with("md5sums=") || trimmed.starts_with("sha1sums=") {
            findings.push(AuditFinding {
                rule_id: "weak-checksum-algo".into(),
                severity: AuditSeverity::Medium,
                line: line_no,
                snippet: trimmed.to_string(),
                rationale: "Uses legacy MD5/SHA1 checksums instead of SHA256/BLAKE2.".into(),
            });
        }

        if trimmed.contains("https://") || trimmed.contains("http://") || trimmed.contains("git+") {
            for tok in trimmed.split_whitespace() {
                let cleaned = tok.trim_matches(|c| matches!(c, '(' | ')' | '\'' | '"' | ';'));
                if cleaned.contains("://") {
                    sources.push(cleaned.to_string());
                }
            }
        }

        for (rule_id, severity, re, rationale) in &rules {
            if re.is_match(trimmed) {
                findings.push(AuditFinding {
                    rule_id: (*rule_id).to_string(),
                    severity: *severity,
                    line: line_no,
                    snippet: trimmed.to_string(),
                    rationale: (*rationale).to_string(),
                });
            }
        }
    }

    let has_remote_tarball = sources
        .iter()
        .any(|s| (s.starts_with("http://") || s.starts_with("https://")) && !s.starts_with("git+"));

    if has_remote_tarball && (!has_strong_checksums || has_skip_checksum) {
        findings.push(AuditFinding {
            rule_id: "unverified-remote-source".into(),
            severity: AuditSeverity::High,
            line: 1,
            snippet: "sha256sums/b2sums missing or SKIP on remote archive".into(),
            rationale: "Remote HTTP(S) archive is not verified with SHA256/SHA512/B2 integrity checksum.".into(),
        });
    }

    let risk_score: u32 = findings
        .iter()
        .map(|f| f.severity.weight())
        .sum::<u32>()
        .min(100);
    let has_blocking = findings
        .iter()
        .any(|f| matches!(f.severity, AuditSeverity::High | AuditSeverity::Critical));

    PkgbuildAuditReport {
        pkgname,
        pkgver,
        sources,
        has_strong_checksums,
        findings,
        risk_score,
        safe_to_auto_build: !has_blocking && risk_score < 30,
    }
}

fn strip_quotes(v: &str) -> String {
    v.trim()
        .trim_matches(|c| matches!(c, '\'' | '"' | '(' | ')'))
        .to_string()
}
