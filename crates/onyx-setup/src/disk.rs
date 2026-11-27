//! `lsblk --json` block device discovery and GPT/EFI/Btrfs subvolume partitioning plan.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Clone, Deserialize)]
pub struct BlockDevice {
    pub name: String,
    pub size: Option<String>,
    pub model: Option<String>,
    #[serde(rename = "type")]
    pub dev_type: String,
}

#[derive(Debug, Deserialize)]
struct LsblkOutput {
    blockdevices: Vec<BlockDevice>,
}

/// Discovers physical disks via `lsblk --json`.
pub fn discover_disks() -> Vec<BlockDevice> {
    let Ok(out) = Command::new("lsblk")
        .args(["--json", "-d", "-o", "NAME,SIZE,MODEL,TYPE"])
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

/// Builds the ordered shell commands to wipe `disk` (e.g. `/dev/vda`), create
/// a 512 MiB EFI FAT32 partition + Btrfs root partition, and create `@`, `@home`,
/// and `@snapshots` subvolumes.
pub fn build_partition_plan(disk: &str) -> Vec<String> {
    let p_prefix = if disk.contains("nvme") || disk.contains("mmcblk") {
        format!("{disk}p")
    } else {
        disk.to_string()
    };
    let efi = format!("{p_prefix}1");
    let root = format!("{p_prefix}2");

    vec![
        format!("sgdisk --zap-all {disk}"),
        format!("sgdisk -n 1:0:+512M -t 1:ef00 -c 1:'ONYX_EFI' {disk}"),
        format!("sgdisk -n 2:0:0 -t 2:8300 -c 2:'ONYX_ROOT' {disk}"),
        format!("mkfs.fat -F32 -n ONYX_EFI {efi}"),
        format!("mkfs.btrfs -f -L ONYX_ROOT {root}"),
        format!("mount {root} /mnt"),
        "btrfs subvolume create /mnt/@".into(),
        "btrfs subvolume create /mnt/@home".into(),
        "btrfs subvolume create /mnt/@snapshots".into(),
        "umount /mnt".into(),
        format!("mount -o noatime,compress=zstd,subvol=@ {root} /mnt"),
        "mkdir -p /mnt/home /mnt/.snapshots /mnt/boot".into(),
        format!("mount -o noatime,compress=zstd,subvol=@home {root} /mnt/home"),
        format!("mount -o noatime,compress=zstd,subvol=@snapshots {root} /mnt/.snapshots"),
        format!("mount {efi} /mnt/boot"),
    ]
}

/// Executes a partition plan command list (used during live ISO installation).
pub fn execute_plan(commands: &[String]) -> Result<()> {
    for cmd in commands {
        let status = Command::new("bash")
            .args(["-euo", "pipefail", "-c", cmd])
            .status()
            .with_context(|| format!("failed to spawn: {cmd}"))?;
        if !status.success() {
            anyhow::bail!("command failed ({}): {cmd}", status);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lsblk_and_builds_btrfs_plan() {
        let json = r#"{"blockdevices":[{"name":"vda","size":"40G","model":"VirtIO","type":"disk"}]}"#;
        let disks = parse_lsblk_json(json);
        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].name, "vda");

        let plan = build_partition_plan("/dev/nvme0n1");
        assert!(plan.iter().any(|c| c.contains("subvol=@home")));
        assert!(plan.iter().any(|c| c.contains("/dev/nvme0n1p1")));
    }
}
