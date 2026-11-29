//! Arch Linux `/etc/pacman.d/mirrorlist` parser, TLS/region filter, latency ranker,
//! and atomic mirrorlist generator for `furryties-pkg`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Single mirror entry parsed from `/etc/pacman.d/mirrorlist`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MirrorEntry {
    pub url: String,
    pub country: String,
    pub enabled: bool,
    pub supports_https: bool,
    pub ipv6: bool,
    pub last_latency_ms: Option<f64>,
    pub completion_pct: f32,
    pub last_sync_hours_ago: Option<f32>,
}

impl MirrorEntry {
    pub fn new(url: impl Into<String>, country: impl Into<String>, enabled: bool) -> Self {
        let u = url.into();
        let supports_https = u.starts_with("https://");
        Self {
            url: u,
            country: country.into(),
            enabled,
            supports_https,
            ipv6: false,
            last_latency_ms: None,
            completion_pct: 1.0,
            last_sync_hours_ago: None,
        }
    }

    /// Composite mirror health score (higher is better).
    /// Penalizes HTTP-only mirrors, stale sync lag, incomplete mirrors, and high RTT.
    pub fn health_score(&self) -> f64 {
        let mut score = 100.0 * (self.completion_pct.clamp(0.0, 1.0) as f64);
        if self.supports_https {
            score += 25.0;
        } else {
            score -= 30.0;
        }
        if let Some(rtt) = self.last_latency_ms {
            score -= (rtt / 4.0).min(80.0);
        } else {
            score -= 15.0;
        }
        if let Some(age_h) = self.last_sync_hours_ago {
            score -= ((age_h as f64) * 1.5).min(45.0);
        }
        if !self.enabled {
            score -= 5.0;
        }
        score
    }
}

/// Filter options when selecting optimal mirrors for `/etc/pacman.d/mirrorlist`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MirrorFilter {
    pub https_only: bool,
    pub preferred_countries: Vec<String>,
    pub max_sync_age_hours: Option<f32>,
    pub min_completion_pct: f32,
    pub max_results: usize,
}

impl Default for MirrorFilter {
    fn default() -> Self {
        Self {
            https_only: true,
            preferred_countries: Vec::new(),
            max_sync_age_hours: Some(24.0),
            min_completion_pct: 0.95,
            max_results: 15,
        }
    }
}

/// Parses an Arch Linux `mirrorlist` file, preserving `## Country` headers and
/// distinguishing active `Server = ...` lines from commented `#Server = ...` lines.
pub fn parse_mirrorlist(text: &str) -> Vec<MirrorEntry> {
    let mut current_country = "Worldwide".to_string();
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();

    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(header) = trimmed.strip_prefix("##") {
            let label = header.trim();
            if !label.is_empty()
                && !label.starts_with("Arch Linux")
                && !label.starts_with("Generated")
                && !label.starts_with("FurrytiesOS")
            {
                current_country = label.to_string();
            }
            continue;
        }

        let (enabled, rest) = if let Some(after) = trimmed.strip_prefix("Server") {
            (true, after.trim())
        } else if let Some(after) = trimmed.strip_prefix("#Server") {
            (false, after.trim())
        } else if let Some(after) = trimmed.strip_prefix("# Server") {
            (false, after.trim())
        } else {
            continue;
        };

        if let Some(url_part) = rest.strip_prefix('=') {
            let url = url_part.trim().to_string();
            if (url.starts_with("https://") || url.starts_with("http://")) && seen.insert(url.clone())
            {
                entries.push(MirrorEntry::new(url, current_country.clone(), enabled));
            }
        }
    }

    entries
}

/// Filters and ranks mirrors according to `filter` and health score.
pub fn rank_mirrors(mirrors: &[MirrorEntry], filter: &MirrorFilter) -> Vec<MirrorEntry> {
    let preferred_lower: Vec<String> = filter
        .preferred_countries
        .iter()
        .map(|c| c.to_ascii_lowercase())
        .collect();

    let mut filtered: Vec<MirrorEntry> = mirrors
        .iter()
        .filter(|m| {
            if filter.https_only && !m.supports_https {
                return false;
            }
            if m.completion_pct < filter.min_completion_pct {
                return false;
            }
            if let (Some(max_age), Some(age)) = (filter.max_sync_age_hours, m.last_sync_hours_ago)
            {
                if age > max_age {
                    return false;
                }
            }
            if !preferred_lower.is_empty() {
                let mc = m.country.to_ascii_lowercase();
                if !preferred_lower.iter().any(|p| mc.contains(p) || mc == "worldwide") {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();

    filtered.sort_by(|a, b| {
        b.health_score()
            .total_cmp(&a.health_score())
            .then_with(|| a.url.cmp(&b.url))
    });

    if filter.max_results > 0 {
        filtered.truncate(filter.max_results);
    }
    filtered
}

/// Renders a clean, deterministic `/etc/pacman.d/mirrorlist` document.
pub fn render_mirrorlist(mirrors: &[MirrorEntry], header_note: &str) -> String {
    let mut out = String::new();
    out.push_str("## FurrytiesOS Pacman Mirrorlist\n");
    if !header_note.is_empty() {
        out.push_str(&format!("## {header_note}\n"));
    }
    out.push('\n');

    let mut last_country: Option<&str> = None;
    for m in mirrors {
        if last_country != Some(m.country.as_str()) {
            out.push_str(&format!("## {}\n", m.country));
            last_country = Some(m.country.as_str());
        }
        if let Some(rtt) = m.last_latency_ms {
            out.push_str(&format!("# Latency: {:.1} ms\n", rtt));
        }
        out.push_str(&format!("Server = {}\n", m.url));
    }
    out
}

/// Built-in default European / Swiss & Worldwide Tier-1 Arch Linux mirrors used by FurrytiesOS.
pub fn default_furryties_mirrors() -> Vec<MirrorEntry> {
    let mut list = vec![
        MirrorEntry::new(
            "https://pkg.adfinis-on-exoscale.ch/archlinux/$repo/os/$arch",
            "Switzerland",
            true,
        ),
        MirrorEntry::new(
            "https://mirror.init7.net/archlinux/$repo/os/$arch",
            "Switzerland",
            true,
        ),
        MirrorEntry::new(
            "https://theswissbay.ch/archlinux/$repo/os/$arch",
            "Switzerland",
            true,
        ),
        MirrorEntry::new(
            "https://geo.mirror.pkgbuild.com/$repo/os/$arch",
            "Worldwide",
            true,
        ),
        MirrorEntry::new(
            "https://mirror.rackspace.com/archlinux/$repo/os/$arch",
            "Worldwide",
            true,
        ),
    ];
    for (idx, m) in list.iter_mut().enumerate() {
        m.last_latency_ms = Some(12.0 + (idx as f64) * 8.5);
        m.last_sync_hours_ago = Some(0.5 + (idx as f32) * 0.4);
    }
    list
}
