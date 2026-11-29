//! Gaming performance profile tuned for Steam, Proton, Vulkan/DRM KMS,
//! MangoHud, and maximum GPU/CPU responsiveness with background AI services paused.

use crate::profiles::ProfileSpec;
use furryties_ipc::types::PerformanceProfile;

/// Builds the declarative Gaming [`ProfileSpec`].
pub fn gaming_spec() -> ProfileSpec {
    ProfileSpec {
        profile: PerformanceProfile::Gaming,
        cpu_governor: "performance",
        energy_perf_preference: "performance",
        nvidia_powermizer_mode: 1, // Prefer Maximum Performance
        nvidia_power_limit_watts: None, // Keep factory/board TDP ceiling
        enable_gamemode: true,
        start_units: &[],
        stop_units: &["ollama.service", "docker.service"],
        sysctl_swappiness: 10,
        description: "Maximum FPS & frame-pacing: CPU performance governor, NVIDIA PowerMizer max-perf, GameMode active, Ollama/Docker paused.",
    }
}

/// Recommended environment variables exported for Proton / Vulkan gaming launches.
pub fn gaming_env_overrides() -> &'static [(&'static str, &'static str)] {
    &[
        ("GAMEMODERUN", "1"),
        ("MANGOHUD", "1"),
        ("__GL_SHADER_DISK_CACHE", "1"),
        ("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1"),
        ("PROTON_ENABLE_NVAPI", "1"),
        ("VKD3D_CONFIG", "dxr11"),
    ]
}
