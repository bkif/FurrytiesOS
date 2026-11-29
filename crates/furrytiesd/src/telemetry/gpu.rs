//! GPU telemetry sampler supporting NVIDIA (`nvidia-smi --query-gpu`),
//! AMD/Intel DRM sysfs fallback (`/sys/class/drm/card*/device`), hwmon fan RPM,
//! and explicit `ServiceState::HardwareFallback` diagnostics.

use furryties_ipc::app_types::{FanReading, ServiceState};
use furryties_ipc::types::GpuMetrics;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Multi-GPU and hardware-fallback aware GPU telemetry sampler.
pub struct GpuSampler {
    enable_nvidia: bool,
}

impl GpuSampler {
    pub fn new() -> Self {
        Self {
            enable_nvidia: true,
        }
    }

    pub fn with_nvidia(enable_nvidia: bool) -> Self {
        Self { enable_nvidia }
    }

    pub fn sample(&self) -> GpuMetrics {
        match self.sample_state() {
            ServiceState::Ready(g) | ServiceState::HardwareFallback { data: g, .. } => g,
            _ => GpuMetrics {
                name: "Virtual / Unknown GPU".into(),
                driver: "drm".into(),
                ..Default::default()
            },
        }
    }

    /// Samples GPU telemetry with explicit [`ServiceState`] distinguishing
    /// native NVIDIA telemetry from DRM sysfs or virtualized fallback.
    pub fn sample_state(&self) -> ServiceState<GpuMetrics> {
        if self.enable_nvidia {
            if let Some(gpus) = sample_nvidia_smi_all() {
                if let Some(primary) = gpus.into_iter().next() {
                    return ServiceState::Ready(primary);
                }
            }
        }
        if let Some(drm) = sample_drm_sysfs_from(Path::new("/sys/class/drm")) {
            return ServiceState::HardwareFallback {
                data: drm,
                reason: "nvidia-smi unavailable; using /sys/class/drm sysfs".into(),
            };
        }
        ServiceState::HardwareFallback {
            data: GpuMetrics {
                name: "Virtual / Software GPU".into(),
                driver: "fallback".into(),
                ..Default::default()
            },
            reason: "no NVIDIA or DRM sysfs device detected".into(),
        }
    }
}

impl Default for GpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

fn sample_nvidia_smi_all() -> Option<Vec<GpuMetrics>> {
    let out = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,driver_version,utilization.gpu,memory.used,memory.total,clocks.current.graphics,clocks.current.memory,temperature.gpu,power.draw,power.limit",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = parse_nvidia_csv_multi(&stdout);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

/// Parses one or more CSV lines returned by `nvidia-smi --format=csv,noheader,nounits`.
pub fn parse_nvidia_csv_multi(output: &str) -> Vec<GpuMetrics> {
    output.lines().filter_map(parse_nvidia_csv).collect()
}

pub fn parse_nvidia_csv(line: &str) -> Option<GpuMetrics> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
    if cols.len() < 10 {
        return None;
    }
    Some(GpuMetrics {
        name: cols[0].to_string(),
        driver: format!("nvidia {}", cols[1]),
        utilization_percent: parse_opt_f32(cols[2]),
        vram_used_mib: parse_opt_u64(cols[3]),
        vram_total_mib: parse_opt_u64(cols[4]),
        core_clock_mhz: parse_opt_u32(cols[5]),
        mem_clock_mhz: parse_opt_u32(cols[6]),
        temperature_c: parse_opt_f32(cols[7]),
        power_draw_watts: parse_opt_f32(cols[8]),
        power_limit_watts: parse_opt_f32(cols[9]),
    })
}

fn parse_opt_f32(raw: &str) -> f32 {
    if raw.eq_ignore_ascii_case("[N/A]") || raw.eq_ignore_ascii_case("N/A") {
        0.0
    } else {
        raw.parse().unwrap_or(0.0)
    }
}

fn parse_opt_u64(raw: &str) -> u64 {
    if raw.eq_ignore_ascii_case("[N/A]") || raw.eq_ignore_ascii_case("N/A") {
        0
    } else {
        raw.parse().unwrap_or(0)
    }
}

fn parse_opt_u32(raw: &str) -> u32 {
    if raw.eq_ignore_ascii_case("[N/A]") || raw.eq_ignore_ascii_case("N/A") {
        0
    } else {
        raw.parse().unwrap_or(0)
    }
}

/// Reads AMD/Intel/VirtIO DRM metrics from a `/sys/class/drm` root directory.
pub fn sample_drm_sysfs_from(base: &Path) -> Option<GpuMetrics> {
    let entries = fs::read_dir(base).ok()?;
    let mut cards: Vec<_> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("card") && !name.contains('-')
        })
        .collect();
    cards.sort_by_key(|e| e.file_name());

    for entry in cards {
        let name = entry.file_name().to_string_lossy().to_string();
        let dev = entry.path().join("device");
        if !dev.exists() {
            continue;
        }
        let util = fs::read_to_string(dev.join("gpu_busy_percent"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .unwrap_or(0.0);
        let vram_used = fs::read_to_string(dev.join("mem_info_vram_used"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0)
            / (1024 * 1024);
        let vram_total = fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0)
            / (1024 * 1024);
        let (temp_c, power_w) = read_device_hwmon(&dev);

        return Some(GpuMetrics {
            name: format!("DRM {name}"),
            driver: "drm-kms".into(),
            utilization_percent: util,
            vram_used_mib: vram_used,
            vram_total_mib: vram_total,
            temperature_c: temp_c,
            power_draw_watts: power_w,
            ..Default::default()
        });
    }
    None
}

fn read_device_hwmon(dev: &Path) -> (f32, f32) {
    let hwmon_root = dev.join("hwmon");
    let Ok(entries) = fs::read_dir(hwmon_root) else {
        return (0.0, 0.0);
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let temp = fs::read_to_string(dir.join("temp1_input"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .map(|mc| mc / 1000.0)
            .unwrap_or(0.0);
        let power = fs::read_to_string(dir.join("power1_average"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .map(|uw| uw / 1_000_000.0)
            .unwrap_or(0.0);
        return (temp, power);
    }
    (0.0, 0.0)
}

/// Parses NVIDIA fan speed percentages returned by `nvidia-smi --query-gpu=name,fan.speed`.
pub fn parse_nvidia_fan_csv(output: &str) -> Vec<FanReading> {
    let mut fans = Vec::new();
    for line in output.lines() {
        let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if cols.len() >= 2 {
            if let Ok(pct) = cols[1].parse::<f32>() {
                fans.push(FanReading {
                    label: format!("{} Fan", cols[0]),
                    rpm: (pct * 30.0) as u32,
                    max_rpm: Some(3000),
                    pwm_percent: Some(pct.clamp(0.0, 100.0)),
                });
            }
        }
    }
    fans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_with_na_fields() {
        let row = "NVIDIA GeForce RTX 4090, 565.77, 42, 4096, 24564, 2520, 10501, 58, [N/A], 450.0";
        let g = parse_nvidia_csv(row).unwrap();
        assert_eq!(g.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(g.vram_used_mib, 4096);
        assert_eq!(g.power_draw_watts, 0.0);
        assert!((g.power_limit_watts - 450.0).abs() < 0.01);
    }
}
