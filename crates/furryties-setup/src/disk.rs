//! `lsblk --json` block device discovery, GPT/EFI/LUKS2/Btrfs partition planning,
//! transport classification, and safe dry-run execution simulator.

use crate::btrfs::{build_btrfs_setup_commands, BtrfsLayout};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;

/// FAT32 EFI System Partition volume label (9 ASCII chars, safely within the 11-char `mkfs.fat` limit).
pub const EFI_VOLUME_LABEL: &str = "FURRY_EFI";

/// Maximum volume label length permitted by FAT32 (`mkfs.fat -n`).
pub const FAT32_MAX_LABEL_LEN: usize = 11;

/// Physical storage transport class used for mount optimization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageTransport {
    Nvme,
    Ssd,
    Hdd,
    Virtio,
    Usb,
    Unknown,
}

/// Discovered physical block device from `lsblk --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockDevice {
    pub name: String,
    pub size: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "type")]
    pub dev_type: String,
    #[serde(default)]
    pub tran: Option<String>,
    #[serde(default)]
    pub rota: Option<bool>,
    #[serde(default)]
    pub rm: Option<bool>,
    #[serde(default)]
    pub mountpoint: Option<String>,
}

impl BlockDevice {
    pub fn dev_path(&self) -> String {
        if self.name.starts_with("/dev/") {
            self.name.clone()
        } else {
            format!("/dev/{}", self.name)
        }
    }

    pub fn transport(&self) -> StorageTransport {
        if let Some(ref t) = self.tran {
            match t.to_ascii_lowercase().as_str() {
                "nvme" => return StorageTransport::Nvme,
                "usb" => return StorageTransport::Usb,
                "virtio" => return StorageTransport::Virtio,
                _ => {}
            }
        }
        if self.name.starts_with("nvme") {
            return StorageTransport::Nvme;
        }
        if self.name.starts_with("vd") {
            return StorageTransport::Virtio;
        }
        match self.rota {
            Some(false) => StorageTransport::Ssd,
            Some(true) => StorageTransport::Hdd,
            None => StorageTransport::Unknown,
        }
    }

    pub fn is_ssd_like(&self) -> bool {
        !matches!(self.transport(), StorageTransport::Hdd)
    }

    pub fn size_gib(&self) -> Option<f64> {
        self.size.as_deref().and_then(parse_human_size_gib)
    }

    pub fn is_removable(&self) -> bool {
        self.rm.unwrap_or(false) || self.transport() == StorageTransport::Usb
    }
}

#[derive(Debug, Deserialize)]
struct LsblkOutput {
    blockdevices: Vec<BlockDevice>,
}

/// Partitioning and LUKS2 encryption options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionOptions {
    pub target_disk: String,
    pub efi_size_mib: u32,
    pub enable_luks2: bool,
    pub luks_mapper_name: String,
    pub ssd_optimizations: bool,
    pub swap_mode: SwapMode,
    pub swapfile_gib: u32,
}

impl Default for PartitionOptions {
    fn default() -> Self {
        Self {
            target_disk: "/dev/sda".into(),
            efi_size_mib: 1024,
            enable_luks2: false,
            luks_mapper_name: "furryties_crypt".into(),
            ssd_optimizations: true,
            swap_mode: SwapMode::Zram,
            swapfile_gib: 8,
        }
    }
}

/// Swap strategy configured by `furryties-setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SwapMode {
    #[default]
    Zram,
    BtrfsSwapfile,
    None,
}

impl SwapMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Zram => "zram (compressed RAM)",
            Self::BtrfsSwapfile => "Btrfs @swap swapfile",
            Self::None => "Disabled",
        }
    }
}

/// Resolved partition device paths for a target disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionPaths {
    pub disk: String,
    pub efi_part: String,
    pub root_part: String,
    pub root_fs_device: String,
}

/// Computes EFI and Root partition paths handling NVMe/MMC `p1` vs SATA/VirtIO `1` naming.
pub fn resolve_partition_paths(disk: &str, enable_luks2: bool, mapper_name: &str) -> PartitionPaths {
    let p_prefix = if disk.contains("nvme") || disk.contains("mmcblk") || disk.contains("loop") {
        format!("{disk}p")
    } else {
        disk.to_string()
    };
    let efi_part = format!("{p_prefix}1");
    let root_part = format!("{p_prefix}2");
    let root_fs_device = if enable_luks2 {
        format!("/dev/mapper/{mapper_name}")
    } else {
        root_part.clone()
    };
    PartitionPaths {
        disk: disk.to_string(),
        efi_part,
        root_part,
        root_fs_device,
    }
}

/// Discovers physical disks via `lsblk --json`.
pub fn discover_disks() -> Vec<BlockDevice> {
    let Ok(out) = Command::new("lsblk")
        .args(["--json", "-d", "-o", "NAME,SIZE,MODEL,TYPE,TRAN,ROTA,RM,MOUNTPOINT"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_lsblk_json(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_lsblk_json(json: &str) -> Vec<BlockDevice> {
    serde_json::from_str::<LsblkOutput>(json)
        .map(|o| {
            o.blockdevices
                .into_iter()
                .filter(|d| d.dev_type == "disk")
                .collect()
        })
        .unwrap_or_default()
}

/// Parses `lsblk` human sizes like `512G`, `1.8T`, `40960M` into GiB.
pub fn parse_human_size_gib(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().to_ascii_uppercase();
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.chars().last()?;
    let (num_str, mult) = match last {
        'T' => (&trimmed[..trimmed.len() - 1], 1024.0),
        'G' => (&trimmed[..trimmed.len() - 1], 1.0),
        'M' => (&trimmed[..trimmed.len() - 1], 1.0 / 1024.0),
        'K' => (&trimmed[..trimmed.len() - 1], 1.0 / (1024.0 * 1024.0)),
        _ => (trimmed.as_str(), 1.0 / (1024.0 * 1024.0 * 1024.0)),
    };
    let val: f64 = num_str.replace(',', ".").parse().ok()?;
    Some(val * mult)
}

/// Builds idempotent pre-partition teardown commands ensuring `/mnt`, swap devices,
/// nested Btrfs subvolumes, mounted partitions on `target_disk`, and any stale LUKS mapper
/// are cleanly unmounted/closed before `wipefs` and `sgdisk`.
pub fn build_pre_partition_cleanup_commands(
    target_disk: &str,
    luks_mapper_name: &str,
) -> Vec<String> {
    vec![
        "swapoff -a 2>/dev/null || true".into(),
        "umount -R /mnt 2>/dev/null || umount -R -l /mnt 2>/dev/null || true".into(),
        format!(
            "for mp in $(lsblk -nr -o MOUNTPOINTS {disk} 2>/dev/null | awk 'NF && $1 != \"[SWAP]\"' | sort -ru); do \
               umount -R \"$mp\" 2>/dev/null || umount -l \"$mp\" 2>/dev/null || true; \
             done",
            disk = target_disk
        ),
        format!(
            "if [ -e /dev/mapper/{mapper} ]; then cryptsetup close {mapper} 2>/dev/null || true; fi",
            mapper = luks_mapper_name
        ),
        format!(
            "partprobe {disk} 2>/dev/null || true; udevadm settle --timeout=10 2>/dev/null || true",
            disk = target_disk
        ),
    ]
}

/// Builds the full ordered GPT + optional LUKS2 + Btrfs subvolume + swap command plan.
pub fn build_partition_plan_with_options(opts: &PartitionOptions, layout: &BtrfsLayout) -> Vec<String> {
    let paths = resolve_partition_paths(&opts.target_disk, opts.enable_luks2, &opts.luks_mapper_name);
    let mut cmds = build_pre_partition_cleanup_commands(&opts.target_disk, &opts.luks_mapper_name);
    cmds.extend([
        format!("wipefs --all --force {}", opts.target_disk),
        format!("sgdisk --zap-all {}", opts.target_disk),
        format!(
            "sgdisk -n 1:0:+{}M -t 1:ef00 -c 1:'{}' {}",
            opts.efi_size_mib.max(512),
            EFI_VOLUME_LABEL,
            opts.target_disk
        ),
        format!(
            "sgdisk -n 2:0:0 -t 2:8300 -c 2:'FURRYTIES_ROOT' {}",
            opts.target_disk
        ),
        format!(
            "partprobe {} && udevadm settle --timeout=10",
            opts.target_disk
        ),
        format!("mkfs.fat -F32 -n {} {}", EFI_VOLUME_LABEL, paths.efi_part),
    ]);

    if opts.enable_luks2 {
        cmds.push(format!(
            "cryptsetup luksFormat --type luks2 --cipher aes-xts-plain64 --key-size 512 --hash sha512 --pbkdf argon2id --label FURRYTIES_LUKS {}",
            paths.root_part
        ));
        cmds.push(format!(
            "cryptsetup open {} {}",
            paths.root_part, opts.luks_mapper_name
        ));
    }

    cmds.push(format!("mkfs.btrfs -f -L FURRYTIES_ROOT {}", paths.root_fs_device));
    cmds.extend(build_btrfs_setup_commands(
        &paths.root_fs_device,
        &paths.efi_part,
        layout,
        opts.ssd_optimizations,
    ));

    if opts.swap_mode == SwapMode::BtrfsSwapfile && opts.swapfile_gib > 0 {
        cmds.push("mkdir -p /mnt/swap".into());
        cmds.push(format!(
            "btrfs filesystem mkswapfile --size {}g --uuid clear /mnt/swap/swapfile",
            opts.swapfile_gib
        ));
        cmds.push("swapon /mnt/swap/swapfile".into());
    }

    cmds
}

/// Legacy single-argument wrapper preserving compatibility.
pub fn build_partition_plan(disk: &str) -> Vec<String> {
    let mut opts = PartitionOptions::default();
    opts.target_disk = disk.to_string();
    build_partition_plan_with_options(&opts, &BtrfsLayout::default())
}

/// Executes or dry-run logs a partition plan command list.
pub fn execute_plan(commands: &[String], dry_run: bool) -> Result<Vec<String>> {
    let mut log = Vec::with_capacity(commands.len());
    for cmd in commands {
        if dry_run {
            log.push(format!("[DRY-RUN] {cmd}"));
            continue;
        }
        let status = Command::new("bash")
            .args(["-euo", "pipefail", "-c", cmd])
            .status()
            .with_context(|| format!("failed to spawn: {cmd}"))?;
        if !status.success() {
            anyhow::bail!("command failed ({}): {cmd}", status);
        }
        log.push(format!("[OK] {cmd}"));
    }
    Ok(log)
}
