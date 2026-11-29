//! Atomic performance profile orchestration (`Gaming`, `DevAi`, `Silent`)
//! managing CPU frequency governors, Intel/AMD EPP, NVIDIA PowerMizer/power
//! limits, `gamemoded`, and `systemd` service units with transactional rollback.

pub mod dev_ai;
pub mod gaming;
pub mod manager;
pub mod silent;

pub use manager::{
    ProfileApplyReport, ProfileExecutor, ProfileManager, ProfileStepOutcome, SystemProfileExecutor,
};

use furryties_ipc::types::PerformanceProfile;

/// Declarative specification for a system performance profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSpec {
    pub profile: PerformanceProfile,
    pub cpu_governor: &'static str,
    pub energy_perf_preference: &'static str,
    pub nvidia_powermizer_mode: u8,
    pub nvidia_power_limit_watts: Option<u32>,
    pub enable_gamemode: bool,
    pub start_units: &'static [&'static str],
    pub stop_units: &'static [&'static str],
    pub sysctl_swappiness: u8,
    pub description: &'static str,
}

impl ProfileSpec {
    pub fn for_profile(profile: PerformanceProfile) -> Self {
        match profile {
            PerformanceProfile::Gaming => gaming::gaming_spec(),
            PerformanceProfile::DevAi => dev_ai::dev_ai_spec(),
            PerformanceProfile::Silent => silent::silent_spec(),
        }
    }
}

/// Convenience helper applying a profile using the default live [`SystemProfileExecutor`].
pub fn apply_profile(profile: PerformanceProfile) -> ProfileSpec {
    let mut mgr = ProfileManager::new(Box::new(SystemProfileExecutor::default()));
    let _ = mgr.apply_atomic(profile);
    ProfileSpec::for_profile(profile)
}
