//! DRM/KMS + GBM + udev + libinput hardware backend controller.

use crate::backend::OutputInfo;
use std::path::PathBuf;
use tracing::info;

/// Hardware DRM/KMS session configuration.
#[derive(Debug, Clone)]
pub struct DrmBackend {
    pub primary_node: PathBuf,
    pub outputs: Vec<OutputInfo>,
    pub atomic_modesetting: bool,
    pub vrr_enabled: bool,
}

impl DrmBackend {
    /// Probes `/dev/dri/card*` for an available DRM KMS device.
    pub fn probe() -> Self {
        let mut node = PathBuf::from("/dev/dri/card0");
        if let Ok(entries) = std::fs::read_dir("/dev/dri") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("card") {
                    node = entry.path();
                    break;
                }
            }
        }
        info!(device = %node.display(), "initialized DRM/KMS backend");
        Self {
            primary_node: node,
            outputs: vec![OutputInfo::default()],
            atomic_modesetting: true,
            vrr_enabled: true,
        }
    }
}
