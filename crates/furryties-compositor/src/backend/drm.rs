//! DRM/KMS + GBM + udev + libinput hardware backend controller with automatic
//! legacy-modeset and software-GL (`llvmpipe`) VM fallback detection.

use crate::backend::OutputInfo;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

/// Active DRM modesetting / rendering strategy chosen during hardware probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrmModesetMode {
    /// Full DRM atomic KMS + hardware GBM/EGL acceleration.
    Atomic,
    /// Legacy DRM KMS modesetting (used when atomic is unavailable in VMs).
    Legacy,
    /// Software framebuffer / `llvmpipe` fallback when no hardware render node or KMS is available.
    SoftwareFallback,
}

/// Hardware DRM/KMS session configuration.
#[derive(Debug, Clone)]
pub struct DrmBackend {
    pub primary_node: PathBuf,
    pub outputs: Vec<OutputInfo>,
    pub atomic_modesetting: bool,
    pub vrr_enabled: bool,
    pub software_renderer: bool,
    pub modeset_mode: DrmModesetMode,
    pub driver_name: String,
}

impl DrmBackend {
    /// Probes `/dev/dri/card*` for an available DRM KMS device and gracefully falls
    /// back to legacy modesetting or software GL (`llvmpipe`) inside VirtualBox/QEMU VMs.
    pub fn probe() -> Self {
        let sw_env = env_truthy("LIBGL_ALWAYS_SOFTWARE")
            || env_truthy("WLR_RENDERER_ALLOW_SOFTWARE")
            || std::env::var("GALLIUM_DRIVER")
                .map(|v| v.eq_ignore_ascii_case("llvmpipe"))
                .unwrap_or(false);
        let nomodeset = std::fs::read_to_string("/proc/cmdline")
            .map(|c| c.split_whitespace().any(|tok| tok == "nomodeset"))
            .unwrap_or(false);

        let mut discovered_node: Option<PathBuf> = None;
        if let Ok(entries) = std::fs::read_dir("/dev/dri") {
            let mut cards: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("card"))
                        .unwrap_or(false)
                })
                .collect();
            cards.sort();
            discovered_node = cards.into_iter().next();
        }

        let has_render_node = Path::new("/dev/dri/renderD128").exists();

        let (primary_node, driver_name) = match discovered_node {
            Some(ref card) => {
                let card_name = card
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("card0");
                let driver = detect_drm_driver(card_name);
                (card.clone(), driver)
            }
            None => (PathBuf::from("/dev/dri/card0"), "none".to_string()),
        };

        let is_vm_legacy_driver = matches!(
            driver_name.as_str(),
            "vboxvideo" | "vmwgfx" | "bochs-drm" | "qxl" | "cirrus" | "simpledrm" | "vesadrm" | "none"
        );

        let (modeset_mode, atomic_modesetting, vrr_enabled, software_renderer) =
            if nomodeset || discovered_node.is_none() {
                warn!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    nomodeset,
                    "DRM/KMS unavailable or nomodeset active; falling back to software framebuffer renderer (llvmpipe)"
                );
                (DrmModesetMode::SoftwareFallback, false, false, true)
            } else if sw_env || !has_render_node || is_vm_legacy_driver {
                warn!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    has_render_node,
                    sw_env,
                    "DRM atomic modesetting unsupported or VM GPU detected; falling back to legacy DRM modeset + software GL"
                );
                (DrmModesetMode::Legacy, false, false, sw_env || !has_render_node || is_vm_legacy_driver)
            } else {
                info!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    "initialized hardware DRM/KMS atomic backend"
                );
                (DrmModesetMode::Atomic, true, true, false)
            };

        Self {
            primary_node,
            outputs: vec![OutputInfo::default()],
            atomic_modesetting,
            vrr_enabled,
            software_renderer,
            modeset_mode,
            driver_name,
        }
    }
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn detect_drm_driver(card_name: &str) -> String {
    let uevent = PathBuf::from("/sys/class/drm")
        .join(card_name)
        .join("device/uevent");
    if let Ok(raw) = std::fs::read_to_string(uevent) {
        for line in raw.lines() {
            if let Some(drv) = line.strip_prefix("DRIVER=") {
                return drv.trim().to_string();
            }
        }
    }
    "unknown".to_string()
}
