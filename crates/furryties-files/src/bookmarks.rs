//! XDG sidebar bookmarks, custom user pins, and Linux `/proc/mounts` volume
//! detector for `furryties-files`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Sidebar shortcut entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub label: String,
    pub path: PathBuf,
    pub icon: String,
    pub pinned: bool,
}

/// Mounted Linux filesystem entry parsed from `/proc/mounts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountedVolume {
    pub device: String,
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub read_only: bool,
    pub label: String,
}

/// Manages sidebar places, user bookmarks, and detected mounted drives.
#[derive(Debug, Clone, Default)]
pub struct BookmarkStore {
    pub places: Vec<Bookmark>,
    pub user_pins: Vec<Bookmark>,
    pub mounts: Vec<MountedVolume>,
}

impl BookmarkStore {
    pub fn discover() -> Self {
        let mut store = Self::default();
        if let Some(home) = dirs::home_dir() {
            store.places.push(Bookmark {
                label: "Home".into(),
                path: home.clone(),
                icon: "home".into(),
                pinned: true,
            });
            for (name, sub, icon) in [
                ("Desktop", "Desktop", "desktop"),
                ("Documents", "Documents", "doc"),
                ("Downloads", "Downloads", "download"),
                ("Pictures", "Pictures", "image"),
                ("Projects", "Projects", "code"),
            ] {
                let p = home.join(sub);
                if p.exists() {
                    store.places.push(Bookmark {
                        label: name.into(),
                        path: p,
                        icon: icon.into(),
                        pinned: true,
                    });
                }
            }
        }
        store.places.push(Bookmark {
            label: "Root /".into(),
            path: PathBuf::from("/"),
            icon: "drive".into(),
            pinned: true,
        });
        store.refresh_mounts();
        store
    }

    pub fn pin(&mut self, label: impl Into<String>, path: PathBuf) -> bool {
        if self.user_pins.iter().any(|b| b.path == path) {
            return false;
        }
        self.user_pins.push(Bookmark {
            label: label.into(),
            path,
            icon: "star".into(),
            pinned: true,
        });
        true
    }

    pub fn unpin(&mut self, path: &Path) -> bool {
        let before = self.user_pins.len();
        self.user_pins.retain(|b| b.path != path);
        self.user_pins.len() != before
    }

    pub fn refresh_mounts(&mut self) {
        if let Ok(raw) = fs::read_to_string("/proc/mounts") {
            self.mounts = parse_proc_mounts(&raw);
        }
    }

    pub fn save_pins(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_string_pretty(&self.user_pins)?)?;
        Ok(())
    }

    pub fn load_pins(&mut self, path: &Path) {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(pins) = serde_json::from_str::<Vec<Bookmark>>(&raw) {
                self.user_pins = pins;
            }
        }
    }
}

/// Parses `/proc/mounts` text into user-relevant block/network filesystems (skipping pseudo-fs noise).
pub fn parse_proc_mounts(content: &str) -> Vec<MountedVolume> {
    const IGNORED_FS: &[&str] = &[
        "proc", "sysfs", "devtmpfs", "devpts", "tmpfs", "cgroup", "cgroup2", "pstore", "bpf",
        "tracefs", "debugfs", "securityfs", "configfs", "fusectl", "mqueue", "hugetlbfs",
        "autofs", "ramfs", "nsfs", "efivarfs",
    ];
    let mut volumes = Vec::new();
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(mnt), Some(fs_type), Some(opts)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if IGNORED_FS.contains(&fs_type) {
            continue;
        }
        let decoded_mnt = mnt.replace("\\040", " ");
        let mount_point = PathBuf::from(&decoded_mnt);
        let label = mount_point
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| "System Root".into());
        let read_only = opts.split(',').any(|o| o == "ro");
        volumes.push(MountedVolume {
            device: dev.to_string(),
            mount_point,
            fs_type: fs_type.to_string(),
            read_only,
            label,
        });
    }
    volumes
}
