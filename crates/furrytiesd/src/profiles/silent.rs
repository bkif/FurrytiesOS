//! Silent / low-power profile prioritizing acoustics, battery longevity,
//! and minimal thermal output.

use crate::profiles::ProfileSpec;
use furryties_ipc::types::PerformanceProfile;

/// Builds the declarative Silent [`ProfileSpec`].
pub fn silent_spec() -> ProfileSpec {
    ProfileSpec {
        profile: PerformanceProfile::Silent,
        cpu_governor: "powersave",
        energy_perf_preference: "power",
        nvidia_powermizer_mode: 0, // Adaptive low-clock
        nvidia_power_limit_watts: Some(150),
        enable_gamemode: false,
        start_units: &[],
        stop_units: &["ollama.service"],
        sysctl_swappiness: 60,
        description: "Whisper-quiet acoustic & power efficiency: powersave governor, EPP power, capped GPU power limit, Ollama stopped.",
    }
}
