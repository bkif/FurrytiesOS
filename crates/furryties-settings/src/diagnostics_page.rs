//! Built-in system health & diagnostics view for `furryties-settings`.
//!
//! Reports the active DRM/KMS backend (`Virtual-1` / `vmwgfx` vs bare-metal GPU),
//! live video wallpaper decoder status, Unix-socket IPC roundtrip latency for
//! `furrytiesd` and `furryties-compositor`, and presence of all 12 workspace binaries.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Instant;

/// Canonical list of all 12 FurrytiesOS native release binaries.
pub const WORKSPACE_BINARIES: [&str; 12] = [
    "furrytiesd",
    "furryties-ctl",
    "furryties-compositor",
    "furryties-shell",
    "furryties-term",
    "furryties-files",
    "furryties-monitor",
    "furryties-setup",
    "furryties-code",
    "furryties-pkg",
    "furryties-settings",
    "furryties-ai",
];

/// Detected DRM/KMS GPU & connector status from `/sys/class/drm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrmDiagnostics {
    pub card_node: String,
    pub driver_name: String,
    pub connected_connectors: Vec<String>,
    pub software_or_vm_gpu: bool,
}

/// Live video wallpaper decoder diagnostic metrics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallpaperDecoderDiagnostics {
    pub source_path: Option<PathBuf>,
    pub is_live_video: bool,
    pub target_resolution: String,
    pub target_fps: u32,
    pub ffmpeg_available: bool,
}

/// IPC socket health and connection latency reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcEndpointHealth {
    pub service_name: String,
    pub socket_path: PathBuf,
    pub exists: bool,
    pub reachable: bool,
    pub connect_latency_ms: Option<f32>,
    pub detail: String,
}

/// Installation status for a single FurrytiesOS binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledBinaryCheck {
    pub name: String,
    pub found: bool,
    pub resolved_path: Option<PathBuf>,
}

/// Complete system health snapshot rendered on the Settings Diagnostics page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemDiagnosticsSnapshot {
    pub generated_at: DateTime<Utc>,
    pub drm: DrmDiagnostics,
    pub wallpaper: WallpaperDecoderDiagnostics,
    pub ipc_endpoints: Vec<IpcEndpointHealth>,
    pub binaries: Vec<InstalledBinaryCheck>,
}

impl SystemDiagnosticsSnapshot {
    pub fn installed_binary_count(&self) -> usize {
        self.binaries.iter().filter(|b| b.found).count()
    }

    /// Formats a clean plain-text diagnostic report suitable for clipboard export or bug reports.
    pub fn format_report(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "FurrytiesOS Diagnostics ({})\n",
            self.generated_at.to_rfc3339()
        ));
        out.push_str(&format!(
            "DRM Backend   : {} ({}) [vm_or_sw={}]\n",
            self.drm.card_node, self.drm.driver_name, self.drm.software_or_vm_gpu
        ));
        out.push_str(&format!(
            "Connectors    : {}\n",
            if self.drm.connected_connectors.is_empty() {
                "none detected".to_string()
            } else {
                self.drm.connected_connectors.join(", ")
            }
        ));
        out.push_str(&format!(
            "Wallpaper     : {} ({}, {} @ {}fps, ffmpeg={})\n",
            self.wallpaper
                .source_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "procedural".into()),
            if self.wallpaper.is_live_video {
                "LIVE VIDEO"
            } else {
                "STATIC"
            },
            self.wallpaper.target_resolution,
            self.wallpaper.target_fps,
            self.wallpaper.ffmpeg_available
        ));
        for ep in &self.ipc_endpoints {
            let lat = ep
                .connect_latency_ms
                .map(|ms| format!("{ms:.2} ms"))
                .unwrap_or_else(|| "n/a".into());
            out.push_str(&format!(
                "IPC {:<10}: {} (exists={}, reachable={}, latency={})\n",
                ep.service_name,
                ep.socket_path.display(),
                ep.exists,
                ep.reachable,
                lat
            ));
        }
        out.push_str(&format!(
            "Binaries      : {}/{} installed\n",
            self.installed_binary_count(),
            self.binaries.len()
        ));
        out
    }
}

/// Collects a full diagnostics snapshot safely without panicking on headless or VM hosts.
pub fn collect_diagnostics(active_wallpaper: Option<&Path>) -> SystemDiagnosticsSnapshot {
    let drm = probe_drm_sysfs(Path::new("/sys/class/drm"));
    let is_live_video = active_wallpaper.is_some_and(furryties_theme::is_video_wallpaper_ext);
    let (target_resolution, target_fps) = if drm.software_or_vm_gpu {
        ("1280x720".to_string(), 24)
    } else {
        ("1920x1080".to_string(), 30)
    };
    let wallpaper = WallpaperDecoderDiagnostics {
        source_path: active_wallpaper.map(Path::to_path_buf),
        is_live_video,
        target_resolution,
        target_fps,
        ffmpeg_available: find_in_path("ffmpeg").is_some(),
    };

    let ipc_endpoints = vec![
        probe_ipc_socket("furrytiesd", &furryties_ipc::resolve_daemon_socket_path()),
        probe_ipc_socket(
            "compositor",
            &furryties_ipc::resolve_compositor_socket_path(),
        ),
    ];

    let search_dirs = default_binary_search_dirs();
    let binaries = probe_workspace_binaries(&search_dirs);

    SystemDiagnosticsSnapshot {
        generated_at: Utc::now(),
        drm,
        wallpaper,
        ipc_endpoints,
        binaries,
    }
}

/// Probes `/sys/class/drm` (or a synthetic sysfs test root) for driver and connected outputs.
pub fn probe_drm_sysfs(drm_root: &Path) -> DrmDiagnostics {
    let mut card_node = "none".to_string();
    let mut driver_name = "unknown".to_string();
    let mut connected_connectors = Vec::new();

    if let Ok(entries) = std::fs::read_dir(drm_root) {
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();

        for name in &names {
            if is_primary_card_name(name) && card_node == "none" {
                card_node = format!("/dev/dri/{name}");
                let drv_path = drm_root.join(name).join("device/driver");
                if let Ok(target) = std::fs::read_link(&drv_path) {
                    if let Some(drv) = target.file_name().and_then(|s| s.to_str()) {
                        driver_name = drv.to_string();
                    }
                } else if let Ok(raw) = std::fs::read_to_string(drm_root.join(name).join("driver"))
                {
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        driver_name = trimmed.to_string();
                    }
                }
            }

            if let Some((_, connector)) = name.split_once('-') {
                let status_path = drm_root.join(name).join("status");
                if let Ok(status) = std::fs::read_to_string(status_path) {
                    if status.trim().eq_ignore_ascii_case("connected") {
                        connected_connectors.push(connector.to_string());
                    }
                }
            }
        }
    }

    let software_or_vm_gpu = matches!(
        driver_name.as_str(),
        "vmwgfx" | "virtio_gpu" | "virtio-pci" | "bochs-drm" | "qxl" | "vboxvideo" | "unknown"
    ) || connected_connectors
        .iter()
        .any(|c| c.starts_with("Virtual"));

    DrmDiagnostics {
        card_node,
        driver_name,
        connected_connectors,
        software_or_vm_gpu,
    }
}

fn is_primary_card_name(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

/// Measures Unix-socket connectability and latency for a FurrytiesOS IPC endpoint.
pub fn probe_ipc_socket(service_name: &str, socket_path: &Path) -> IpcEndpointHealth {
    let exists = socket_path.exists();
    if !exists {
        return IpcEndpointHealth {
            service_name: service_name.to_string(),
            socket_path: socket_path.to_path_buf(),
            exists: false,
            reachable: false,
            connect_latency_ms: None,
            detail: "socket file not present".into(),
        };
    }

    #[cfg(unix)]
    {
        let start = Instant::now();
        match std::os::unix::net::UnixStream::connect(socket_path) {
            Ok(_stream) => {
                let ms = start.elapsed().as_secs_f32() * 1000.0;
                IpcEndpointHealth {
                    service_name: service_name.to_string(),
                    socket_path: socket_path.to_path_buf(),
                    exists: true,
                    reachable: true,
                    connect_latency_ms: Some(ms),
                    detail: "connected".into(),
                }
            }
            Err(err) => IpcEndpointHealth {
                service_name: service_name.to_string(),
                socket_path: socket_path.to_path_buf(),
                exists: true,
                reachable: false,
                connect_latency_ms: None,
                detail: format!("connect failed: {err}"),
            },
        }
    }

    #[cfg(not(unix))]
    {
        IpcEndpointHealth {
            service_name: service_name.to_string(),
            socket_path: socket_path.to_path_buf(),
            exists: true,
            reachable: false,
            connect_latency_ms: None,
            detail: "unix domain sockets unsupported on target".into(),
        }
    }
}

/// Checks each of the 12 workspace binaries across `search_dirs`.
pub fn probe_workspace_binaries(search_dirs: &[PathBuf]) -> Vec<InstalledBinaryCheck> {
    WORKSPACE_BINARIES
        .iter()
        .map(|&name| {
            let resolved = search_dirs
                .iter()
                .map(|d| d.join(name))
                .find(|p| p.is_file());
            InstalledBinaryCheck {
                name: name.to_string(),
                found: resolved.is_some(),
                resolved_path: resolved,
            }
        })
        .collect()
}

fn default_binary_search_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")];
    if let Some(path_var) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&path_var) {
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    dirs
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    default_binary_search_dirs()
        .into_iter()
        .map(|d| d.join(binary))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_synthetic_drm_vmwgfx_and_workspace_binaries() {
        let root = std::env::temp_dir().join(format!(
            "furryties-diagnostics-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);

        let drm_dir = root.join("drm");
        std::fs::create_dir_all(drm_dir.join("card0")).unwrap();
        std::fs::write(drm_dir.join("card0/driver"), "vmwgfx\n").unwrap();
        std::fs::create_dir_all(drm_dir.join("card0-Virtual-1")).unwrap();
        std::fs::write(drm_dir.join("card0-Virtual-1/status"), "connected\n").unwrap();
        std::fs::create_dir_all(drm_dir.join("card0-Virtual-2")).unwrap();
        std::fs::write(drm_dir.join("card0-Virtual-2/status"), "disconnected\n").unwrap();

        let drm = probe_drm_sysfs(&drm_dir);
        assert_eq!(drm.card_node, "/dev/dri/card0");
        assert_eq!(drm.driver_name, "vmwgfx");
        assert_eq!(drm.connected_connectors, vec!["Virtual-1"]);
        assert!(drm.software_or_vm_gpu);

        let bin_dir = root.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(bin_dir.join("furryties-compositor"), b"elf").unwrap();
        std::fs::write(bin_dir.join("furryties-shell"), b"elf").unwrap();

        let checks = probe_workspace_binaries(&[bin_dir]);
        assert_eq!(checks.len(), 12);
        assert_eq!(checks.iter().filter(|c| c.found).count(), 2);

        let missing_ep = probe_ipc_socket("furrytiesd", &root.join("missing.sock"));
        assert!(!missing_ep.exists);
        assert!(!missing_ep.reachable);

        let _ = std::fs::remove_dir_all(&root);
    }
}
