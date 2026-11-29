//! Dev-AI workstation profile tuned for Rust compilation, Docker containers,
//! VS Code / `furryties-code`, and local Ollama LLM inference.

use crate::profiles::ProfileSpec;
use furryties_ipc::types::PerformanceProfile;

/// Builds the declarative Dev-AI [`ProfileSpec`].
pub fn dev_ai_spec() -> ProfileSpec {
    ProfileSpec {
        profile: PerformanceProfile::DevAi,
        cpu_governor: "schedutil",
        energy_perf_preference: "balance_performance",
        nvidia_powermizer_mode: 2, // Auto / Adaptive CUDA boost
        nvidia_power_limit_watts: None,
        enable_gamemode: false,
        start_units: &["docker.service", "ollama.service"],
        stop_units: &[],
        sysctl_swappiness: 30,
        description: "Balanced workstation & local AI: schedutil governor, Docker and Ollama enabled for local LLM inference and containers.",
    }
}

/// Environment variables tuned for local Ollama CUDA/Vulkan offloading.
pub fn dev_ai_env_overrides() -> &'static [(&'static str, &'static str)] {
    &[
        ("OLLAMA_FLASH_ATTENTION", "1"),
        ("OLLAMA_KV_CACHE_TYPE", "q8_0"),
        ("RUSTC_WRAPPER", ""),
    ]
}
