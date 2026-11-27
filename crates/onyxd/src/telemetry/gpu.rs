//! GPU telemetry sampler supporting NVIDIA (`nvidia-smi --query-gpu`) with
//! automatic sysfs DRM fallback for AMD/Intel/VirtIO GPUs.

use onyx_ipc::types::GpuMetrics;
use std::fs;
use std::process::Command;

/// Stateless GPU telemetry sampler.
pub struct GpuSampler;

impl GpuSampler {
    pub fn new() -> Self {
        Self
    }

    pub fn sample(&self) -> GpuMetrics {
        if let Some(nv) = sample_nvidia_smi() {
            return nv;
        }
        sample_drm_sysfs().unwrap_or_else(|| GpuMetrics {
            name: "Virtual / Unknown GPU".into(),
            driver: "drm".into(),
            ..Default::default()
        })
    }
}

impl Default for GpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

fn sample_nvidia_smi() -> Option<GpuMetrics> {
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
    let line = String::from_utf8_lossy(&out.stdout);
    parse_nvidia_csv(line.lines().next()?)
}

pub fn parse_nvidia_csv(line: &str) -> Option<GpuMetrics> {
    let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if cols.len() < 10 {
        return None;
    }
    Some(GpuMetrics {
        name: cols[0].to_string(),
        driver: format!("nvidia {}", cols[1]),
        utilization_percent: cols[2].parse().unwrap_or(0.0),
        vram_used_mib: cols[3].parse().unwrap_or(0),
        vram_total_mib: cols[4].parse().unwrap_or(0),
        core_clock_mhz: cols[5].parse().unwrap_or(0),
        mem_clock_mhz: cols[6].parse().unwrap_or(0),
        temperature_c: cols[7].parse().unwrap_or(0.0),
        power_draw_watts: cols[8].parse().unwrap_or(0.0),
        power_limit_watts: cols[9].parse().unwrap_or(0.0),
    })
}

fn sample_drm_sysfs() -> Option<GpuMetrics> {
    let entries = fs::read_dir("/sys/class/drm").ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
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
        return Some(GpuMetrics {
            name: format!("DRM {name}"),
            driver: "drm-kms".into(),
            utilization_percent: util,
            vram_used_mib: vram_used,
            vram_total_mib: vram_total,
            ..Default::default()
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv() {
        let row = "NVIDIA GeForce RTX 4090, 565.77, 42, 4096, 24564, 2520, 10501, 58, 185.4, 450.0";
        let g = parse_nvidia_csv(row).unwrap();
        assert_eq!(g.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(g.vram_used_mib, 4096);
        assert_eq!(g.core_clock_mhz, 2520);
        assert!((g.power_draw_watts - 185.4).abs() < 0.01);
    }
}
