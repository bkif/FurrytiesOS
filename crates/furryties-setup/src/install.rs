//! Arch Linux installation planner: `pacstrap`, `fr_CH.UTF-8` locale, `ch-fr` keymap,
//! LUKS2 + Btrfs subvolumes, `systemd-boot` / `GRUB2`, zram, and modular GPU / Gaming / Dev-AI stacks.

use crate::bootloader::{
    generate_grub_defaults, generate_mkinitcpio_hooks, generate_systemd_boot_entries,
    generate_systemd_boot_loader_conf, BootSpec, BootloaderKind, CpuMicrocode,
};
use crate::btrfs::{generate_fstab, BtrfsLayout};
use crate::disk::{build_partition_plan_with_options, PartitionOptions, SwapMode};
use crate::locale::{
    default_swiss_french_preset, render_locale_conf, render_vconsole_conf, render_xkb_environment,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

/// Kernel flavor selectable in `furryties-setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum KernelFlavor {
    #[default]
    LinuxZen,
    Linux,
    LinuxLts,
}

impl KernelFlavor {
    pub fn package_name(self) -> &'static str {
        match self {
            Self::LinuxZen => "linux-zen",
            Self::Linux => "linux",
            Self::LinuxLts => "linux-lts",
        }
    }

    pub fn headers_package(self) -> &'static str {
        match self {
            Self::LinuxZen => "linux-zen-headers",
            Self::Linux => "linux-headers",
            Self::LinuxLts => "linux-lts-headers",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LinuxZen => "linux-zen (Low-latency desktop/gaming)",
            Self::Linux => "linux (Mainline Arch)",
            Self::LinuxLts => "linux-lts (Long-Term Support)",
        }
    }
}

/// GPU driver stack option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GpuStack {
    #[default]
    NvidiaOpen,
    NvidiaDkms,
    AmdMesa,
    IntelMesa,
    VmVirtio,
}

impl GpuStack {
    pub fn label(self) -> &'static str {
        match self {
            Self::NvidiaOpen => "NVIDIA Open Kernel (RTX 20/30/40/50)",
            Self::NvidiaDkms => "NVIDIA DKMS Proprietary",
            Self::AmdMesa => "AMD Radeon (Mesa RADV + ROCm ready)",
            Self::IntelMesa => "Intel Arc/Iris (Mesa ANV)",
            Self::VmVirtio => "QEMU/KVM VirtIO-GPU (Mesa virgl)",
        }
    }

    pub fn is_nvidia(self) -> bool {
        matches!(self, Self::NvidiaOpen | Self::NvidiaDkms)
    }
}

/// User-selected installation configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallConfig {
    pub target_disk: String,
    pub hostname: String,
    pub username: String,
    pub locale: String,
    pub keymap: String,
    pub xkb_layout: String,
    pub xkb_variant: String,
    pub timezone: String,
    pub kernel: KernelFlavor,
    pub bootloader: BootloaderKind,
    pub microcode: CpuMicrocode,
    pub gpu_stack: GpuStack,
    pub enable_luks2: bool,
    pub luks_mapper_name: String,
    #[serde(skip_serializing)]
    pub luks_passphrase_hint: Option<String>,
    pub swap_mode: SwapMode,
    pub swapfile_gib: u32,
    pub ssd_optimizations: bool,
    pub install_nvidia: bool,
    pub install_gaming: bool,
    pub install_dev_ai: bool,
}

impl Default for InstallConfig {
    fn default() -> Self {
        let ch_fr = default_swiss_french_preset();
        Self {
            target_disk: "/dev/vda".into(),
            hostname: "furryties".into(),
            username: "furryties".into(),
            locale: ch_fr.locale,
            keymap: ch_fr.vconsole_keymap,
            xkb_layout: ch_fr.xkb_layout,
            xkb_variant: ch_fr.xkb_variant,
            timezone: ch_fr.timezone,
            kernel: KernelFlavor::LinuxZen,
            bootloader: BootloaderKind::SystemdBoot,
            microcode: CpuMicrocode::Auto,
            gpu_stack: GpuStack::NvidiaOpen,
            enable_luks2: false,
            luks_mapper_name: "furryties_crypt".into(),
            luks_passphrase_hint: None,
            swap_mode: SwapMode::Zram,
            swapfile_gib: 8,
            ssd_optimizations: true,
            install_nvidia: true,
            install_gaming: true,
            install_dev_ai: true,
        }
    }
}

impl InstallConfig {
    pub fn partition_options(&self) -> PartitionOptions {
        PartitionOptions {
            target_disk: self.target_disk.clone(),
            efi_size_mib: 1024,
            enable_luks2: self.enable_luks2,
            luks_mapper_name: self.luks_mapper_name.clone(),
            ssd_optimizations: self.ssd_optimizations,
            swap_mode: self.swap_mode,
            swapfile_gib: self.swapfile_gib,
        }
    }

    pub fn boot_spec(&self) -> BootSpec {
        BootSpec {
            bootloader: self.bootloader,
            kernel_package: self.kernel.package_name().into(),
            root_part_uuid_placeholder: "LABEL=FURRYTIES_ROOT".into(),
            enable_luks2: self.enable_luks2,
            luks_mapper_name: self.luks_mapper_name.clone(),
            nvidia_modeset: self.install_nvidia || self.gpu_stack.is_nvidia(),
            use_zram: self.swap_mode == SwapMode::Zram,
            microcode: self.microcode,
            timeout_secs: 3,
        }
    }
}

/// Complete serializable installation blueprint produced by `furryties-setup`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallationPlan {
    pub generated_at: DateTime<Utc>,
    pub config: InstallConfig,
    pub partition_commands: Vec<String>,
    pub packages: Vec<String>,
    pub fstab: String,
    pub loader_conf: String,
    pub primary_boot_entry: String,
    pub fallback_boot_entry: String,
    pub grub_defaults: Option<String>,
    pub mkinitcpio_hooks: String,
    pub locale_conf: String,
    pub vconsole_conf: String,
    pub xkb_environment: String,
    pub chroot_script: String,
}

/// Computes the complete `pacstrap` package list for `cfg`.
pub fn resolve_packages(cfg: &InstallConfig) -> Vec<&'static str> {
    let mut pkgs = vec![
        "base",
        cfg.kernel.package_name(),
        cfg.kernel.headers_package(),
        "linux-firmware",
        "btrfs-progs",
        "dosfstools",
        "networkmanager",
        "bluez",
        "bluez-utils",
        "pipewire",
        "pipewire-alsa",
        "pipewire-pulse",
        "pipewire-jack",
        "wireplumber",
        "sudo",
        "seatd",
        "polkit",
        "xorg-xwayland",
        "wayland",
        "mesa",
        "vulkan-icd-loader",
        "ffmpeg",
        "terminus-font",
        "noto-fonts",
        "ttf-jetbrains-mono-nerd",
    ];

    if let Some(ucode) = cfg.microcode.package_name() {
        pkgs.push(ucode);
    }

    if cfg.enable_luks2 {
        pkgs.push("cryptsetup");
    }
    if cfg.swap_mode == SwapMode::Zram {
        pkgs.push("zram-generator");
    }
    if cfg.bootloader == BootloaderKind::Grub2 {
        pkgs.extend(["grub", "efibootmgr", "grub-btrfs"]);
    }

    if cfg.install_nvidia || cfg.gpu_stack.is_nvidia() {
        match cfg.gpu_stack {
            GpuStack::NvidiaOpen => pkgs.extend([
                "nvidia-open-dkms",
                "nvidia-utils",
                "lib32-nvidia-utils",
                "egl-wayland",
            ]),
            _ => pkgs.extend([
                "nvidia-dkms",
                "nvidia-utils",
                "lib32-nvidia-utils",
                "egl-wayland",
            ]),
        }
    } else {
        match cfg.gpu_stack {
            GpuStack::AmdMesa => pkgs.extend(["vulkan-radeon", "lib32-vulkan-radeon", "libva-mesa-driver"]),
            GpuStack::IntelMesa => pkgs.extend(["vulkan-intel", "intel-media-driver"]),
            GpuStack::VmVirtio => pkgs.extend(["vulkan-virtio", "qemu-guest-agent"]),
            _ => {}
        }
    }

    if cfg.install_gaming {
        pkgs.extend(["steam", "gamemode", "mangohud", "wine-staging", "gamescope"]);
    }
    if cfg.install_dev_ai {
        pkgs.extend([
            "git",
            "docker",
            "docker-compose",
            "ollama",
            "rustup",
            "base-devel",
            "ripgrep",
            "fd",
        ]);
    }

    pkgs.sort_unstable();
    pkgs.dedup();
    pkgs
}

/// Generates post-`pacstrap` chroot configuration commands (`systemd-boot`/`GRUB2`,
/// `fr_CH.UTF-8` locale, `ch-fr` vconsole + XKB, zram, user + sudoers, `furrytiesd.service`).
pub fn build_chroot_script(cfg: &InstallConfig) -> String {
    let boot_cmd = match cfg.bootloader {
        BootloaderKind::SystemdBoot => "bootctl install".to_string(),
        BootloaderKind::Grub2 => {
            "grub-install --target=x86_64-efi --efi-directory=/boot --bootloader-id=FURRYTIES && grub-mkconfig -o /boot/grub/grub.cfg".to_string()
        }
    };
    let zram_block = if cfg.swap_mode == SwapMode::Zram {
        "mkdir -p /etc/systemd && printf '[zram0]\\nzram-size = min(ram / 2, 16384)\\ncompression-algorithm = zstd\\n' > /etc/systemd/zram-generator.conf\n"
    } else {
        ""
    };
    let docker_enable = if cfg.install_dev_ai {
        "systemctl enable docker ollama\n"
    } else {
        ""
    };
    let hooks = generate_mkinitcpio_hooks(cfg.enable_luks2);

    format!(
        "#!/usr/bin/env bash\n\
         set -euo pipefail\n\
         ln -sf /usr/share/zoneinfo/{tz} /etc/localtime\n\
         hwclock --systohc\n\
         grep -q '^{locale} UTF-8' /etc/locale.gen || echo '{locale} UTF-8' >> /etc/locale.gen\n\
         locale-gen\n\
         printf 'LANG={locale}\\nLC_COLLATE=C\\n' > /etc/locale.conf\n\
         printf 'KEYMAP={keymap}\\nFONT=ter-v16n\\n' > /etc/vconsole.conf\n\
         printf 'XKB_DEFAULT_LAYOUT={xkb_layout}\\nXKB_DEFAULT_VARIANT={xkb_variant}\\n' >> /etc/environment\n\
         echo '{host}' > /etc/hostname\n\
         sed -i 's|^HOOKS=.*|{hooks}|' /etc/mkinitcpio.conf\n\
         mkinitcpio -P\n\
         id -u {user} >/dev/null 2>&1 || useradd -m -G wheel,video,audio,seat,docker -s /bin/bash {user}\n\
         echo '%wheel ALL=(ALL:ALL) ALL' > /etc/sudoers.d/10-wheel\n\
         chmod 440 /etc/sudoers.d/10-wheel\n\
         {zram_block}\
         {boot_cmd}\n\
         systemctl enable NetworkManager bluetooth seatd furrytiesd\n\
         {docker_enable}",
        tz = cfg.timezone,
        locale = cfg.locale,
        keymap = cfg.keymap,
        xkb_layout = cfg.xkb_layout,
        xkb_variant = cfg.xkb_variant,
        host = cfg.hostname,
        user = cfg.username,
    )
}

/// Synthesizes a complete deterministic [`InstallationPlan`] for preview, export, or execution.
pub fn build_full_installation_plan(cfg: &InstallConfig) -> InstallationPlan {
    let layout = BtrfsLayout::default();
    let part_opts = cfg.partition_options();
    let partition_commands = build_partition_plan_with_options(&part_opts, &layout);
    let packages = resolve_packages(cfg).into_iter().map(String::from).collect();
    let root_id = if cfg.enable_luks2 {
        format!("/dev/mapper/{}", cfg.luks_mapper_name)
    } else {
        "LABEL=FURRYTIES_ROOT".into()
    };
    let fstab = generate_fstab(
        &root_id,
        "LABEL=FURRYTIES_EFI",
        &layout,
        cfg.ssd_optimizations,
        cfg.swap_mode == SwapMode::BtrfsSwapfile,
    );
    let boot_spec = cfg.boot_spec();
    let loader_conf = generate_systemd_boot_loader_conf(boot_spec.timeout_secs);
    let (primary_boot_entry, fallback_boot_entry) = generate_systemd_boot_entries(&boot_spec);
    let grub_defaults = if cfg.bootloader == BootloaderKind::Grub2 {
        Some(generate_grub_defaults(&boot_spec))
    } else {
        None
    };

    InstallationPlan {
        generated_at: Utc::now(),
        config: cfg.clone(),
        partition_commands,
        packages,
        fstab,
        loader_conf,
        primary_boot_entry,
        fallback_boot_entry,
        grub_defaults,
        mkinitcpio_hooks: generate_mkinitcpio_hooks(cfg.enable_luks2),
        locale_conf: render_locale_conf(&cfg.locale),
        vconsole_conf: render_vconsole_conf(&cfg.keymap),
        xkb_environment: render_xkb_environment(&cfg.xkb_layout, &cfg.xkb_variant),
        chroot_script: build_chroot_script(cfg),
    }
}

/// Execution phase within [`execute_installation_plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallPhase {
    PartitionAndMount,
    Pacstrap,
    SystemConfig,
    Bootloader,
    ChrootFinalize,
}

/// Structured audit entry produced for each executed (or simulated) installation step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallStepLog {
    pub phase: InstallPhase,
    pub description: String,
    pub dry_run: bool,
}

/// Command & filesystem execution abstraction enabling safe dry-runs, unit testing,
/// and live installation onto `/mnt`.
pub trait InstallExecutor {
    fn is_dry_run(&self) -> bool;
    fn run_shell(&self, cmd: &str) -> Result<()>;
    fn create_dir_all(&self, path: &Path) -> Result<()>;
    fn write_file(&self, path: &Path, content: &str) -> Result<()>;
}

/// Non-destructive executor recording every command and target file without touching disks.
#[derive(Debug, Default)]
pub struct DryRunInstallExecutor {
    pub recorded_commands: Mutex<Vec<String>>,
    pub recorded_files: Mutex<Vec<String>>,
}

impl InstallExecutor for DryRunInstallExecutor {
    fn is_dry_run(&self) -> bool {
        true
    }

    fn run_shell(&self, cmd: &str) -> Result<()> {
        if let Ok(mut guard) = self.recorded_commands.lock() {
            guard.push(cmd.to_string());
        }
        Ok(())
    }

    fn create_dir_all(&self, _path: &Path) -> Result<()> {
        Ok(())
    }

    fn write_file(&self, path: &Path, _content: &str) -> Result<()> {
        if let Ok(mut guard) = self.recorded_files.lock() {
            guard.push(path.display().to_string());
        }
        Ok(())
    }
}

/// Live system executor running shell commands via `bash -euo pipefail -c` and writing
/// generated configuration files directly into `/mnt`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemInstallExecutor;

impl InstallExecutor for SystemInstallExecutor {
    fn is_dry_run(&self) -> bool {
        false
    }

    fn run_shell(&self, cmd: &str) -> Result<()> {
        let status = Command::new("bash")
            .args(["-euo", "pipefail", "-c", cmd])
            .status()
            .with_context(|| format!("failed to spawn installer command: {cmd}"))?;
        if !status.success() {
            anyhow::bail!("installer command exited with status {status}: {cmd}");
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(path)
            .with_context(|| format!("failed to create directory {}", path.display()))
    }

    fn write_file(&self, path: &Path, content: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create parent dir {}", parent.display()))?;
        }
        std::fs::write(path, content)
            .with_context(|| format!("failed to write {}", path.display()))
    }
}

/// Executes all five phases of an [`InstallationPlan`] using the provided [`InstallExecutor`]:
/// 1. GPT / LUKS2 / Btrfs subvolume partitioning and `/mnt` mounting
/// 2. `pacstrap -K /mnt` package installation
/// 3. Writing `/mnt/etc/{fstab,locale.conf,vconsole.conf,environment}`
/// 4. Writing `systemd-boot` or `GRUB2` bootloader configuration files
/// 5. Executing the post-install script inside `arch-chroot /mnt` and cleaning up
pub fn execute_installation_plan(
    plan: &InstallationPlan,
    executor: &dyn InstallExecutor,
) -> Result<Vec<InstallStepLog>> {
    let mut logs = Vec::new();
    let dry_run = executor.is_dry_run();

    // Phase 1: Partitioning, LUKS2 formatting, and Btrfs subvolume mounting
    for cmd in &plan.partition_commands {
        executor.run_shell(cmd)?;
        logs.push(InstallStepLog {
            phase: InstallPhase::PartitionAndMount,
            description: cmd.clone(),
            dry_run,
        });
    }

    // Phase 2: Base + GPU + desktop/gaming/dev-ai pacstrap
    let pacstrap_cmd = format!("pacstrap -K /mnt {}", plan.packages.join(" "));
    executor.run_shell(&pacstrap_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: pacstrap_cmd,
        dry_run,
    });

    // Phase 3: System configuration files under /mnt/etc
    let etc_files = [
        (Path::new("/mnt/etc/fstab"), plan.fstab.as_str()),
        (Path::new("/mnt/etc/locale.conf"), plan.locale_conf.as_str()),
        (Path::new("/mnt/etc/vconsole.conf"), plan.vconsole_conf.as_str()),
        (Path::new("/mnt/etc/environment"), plan.xkb_environment.as_str()),
    ];
    for (path, content) in etc_files {
        executor.write_file(path, content)?;
        logs.push(InstallStepLog {
            phase: InstallPhase::SystemConfig,
            description: format!("write {}", path.display()),
            dry_run,
        });
    }

    // Phase 4: Bootloader configuration files
    match plan.config.bootloader {
        BootloaderKind::SystemdBoot => {
            executor.create_dir_all(Path::new("/mnt/boot/loader/entries"))?;
            let boot_files = [
                (Path::new("/mnt/boot/loader/loader.conf"), plan.loader_conf.as_str()),
                (
                    Path::new("/mnt/boot/loader/entries/furryties.conf"),
                    plan.primary_boot_entry.as_str(),
                ),
                (
                    Path::new("/mnt/boot/loader/entries/furryties-fallback.conf"),
                    plan.fallback_boot_entry.as_str(),
                ),
            ];
            for (path, content) in boot_files {
                executor.write_file(path, content)?;
                logs.push(InstallStepLog {
                    phase: InstallPhase::Bootloader,
                    description: format!("write {}", path.display()),
                    dry_run,
                });
            }
        }
        BootloaderKind::Grub2 => {
            if let Some(ref grub_defaults) = plan.grub_defaults {
                let path = Path::new("/mnt/etc/default/grub");
                executor.write_file(path, grub_defaults)?;
                logs.push(InstallStepLog {
                    phase: InstallPhase::Bootloader,
                    description: format!("write {}", path.display()),
                    dry_run,
                });
            }
        }
    }

    // Phase 5: Write & execute chroot finalization script
    let chroot_script_path = Path::new("/mnt/root/furryties-chroot-install.sh");
    executor.write_file(chroot_script_path, &plan.chroot_script)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::ChrootFinalize,
        description: format!("write {}", chroot_script_path.display()),
        dry_run,
    });

    let chroot_cmd =
        "arch-chroot /mnt bash -euo pipefail /root/furryties-chroot-install.sh && rm -f /mnt/root/furryties-chroot-install.sh";
    executor.run_shell(chroot_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::ChrootFinalize,
        description: chroot_cmd.into(),
        dry_run,
    });

    Ok(logs)
}
