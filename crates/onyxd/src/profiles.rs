//! Atomic performance profile switcher (`Gaming`, `DevAi`, `Silent`) managing
//! CPU frequency governors and `systemd` service units (`docker.service`, `ollama.service`).

use onyx_ipc::types::PerformanceProfile;
use std::fs;
use std::process::Command;
use tracing::{info, warn};

/// Declarative specification for a performance profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSpec {
    pub profile: PerformanceProfile,
    pub cpu_governor: &'static str,
    pub start_units: &'static [&'static str],
    pub stop_units: &'static [&'static str],
}

impl ProfileSpec {
    pub fn for_profile(profile: PerformanceProfile) -> Self {
        match profile {
            PerformanceProfile::Gaming => Self {
                profile,
                cpu_governor: "performance",
                start_units: &[],
                stop_units: &["ollama.service", "docker.service"],
            },
            PerformanceProfile::DevAi => Self {
                profile,
                cpu_governor: "schedutil",
                start_units: &["docker.service", "ollama.service"],
                stop_units: &[],
            },
            PerformanceProfile::Silent => Self {
                profile,
                cpu_governor: "powersave",
                start_units: &[],
                stop_units: &["ollama.service"],
            },
        }
    }
}

/// Applies the requested [`PerformanceProfile`] best-effort (tolerating
/// unprivileged environments where `/sys` or `systemctl` may deny writes).
pub fn apply_profile(profile: PerformanceProfile) -> ProfileSpec {
    let spec = ProfileSpec::for_profile(profile);
    info!(profile = %profile, governor = spec.cpu_governor, "applying performance profile");

    apply_cpu_governor(spec.cpu_governor);
    for unit in spec.stop_units {
        manage_systemd_unit("stop", unit);
    }
    for unit in spec.start_units {
        manage_systemd_unit("start", unit);
    }
    spec
}

fn apply_cpu_governor(governor: &str) {
    let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let gov_path = entry.path().join("cpufreq/scaling_governor");
        if gov_path.exists() {
            if let Err(err) = fs::write(&gov_path, governor) {
                warn!(path = %gov_path.display(), ?err, "unable to set CPU governor");
                break;
            }
        }
    }
}

fn manage_systemd_unit(action: &str, unit: &str) {
    match Command::new("systemctl").args([action, unit]).status() {
        Ok(st) if st.success() => info!(action, unit, "systemd unit updated"),
        Ok(st) => warn!(action, unit, code = ?st.code(), "systemctl returned non-zero"),
        Err(err) => warn!(action, unit, ?err, "failed to invoke systemctl"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_specs_match_requirements() {
        let g = ProfileSpec::for_profile(PerformanceProfile::Gaming);
        assert_eq!(g.cpu_governor, "performance");
        assert!(g.stop_units.contains(&"docker.service"));

        let d = ProfileSpec::for_profile(PerformanceProfile::DevAi);
        assert!(d.start_units.contains(&"ollama.service"));

        let s = ProfileSpec::for_profile(PerformanceProfile::Silent);
        assert_eq!(s.cpu_governor, "powersave");
    }
}
