//! Arch Linux installation planner: `pacstrap`, `fr_CH.UTF-8` locale, `ch-fr` keymap,
//! LUKS2 + Btrfs subvolumes, `systemd-boot` / `GRUB2`, zram, and modular GPU / Gaming / Dev-AI stacks.

use crate::bootloader::{
    generate_grub_defaults, generate_mkinitcpio_hooks, generate_systemd_boot_entries,
    generate_systemd_boot_loader_conf, BootSpec, BootloaderKind, CpuMicrocode,
};
use crate::btrfs::{generate_fstab, BtrfsLayout};
use crate::disk::{
    build_partition_plan_with_options, BlockDevice, PartitionOptions, SwapMode, EFI_VOLUME_LABEL,
};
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
            Self::VmVirtio => "Virtual Machine / Mesa (VirtualBox / QEMU / VMware)",
        }
    }

    pub fn is_nvidia(self) -> bool {
        matches!(self, Self::NvidiaOpen | Self::NvidiaDkms)
    }
}

/// Pure classifier inspecting DMI product/vendor strings to detect VirtualBox,
/// QEMU/KVM, VMware, Hyper-V, Xen, or Parallels virtual machines.
pub fn is_virtual_machine_hint(product_name: &str, sys_vendor: &str) -> bool {
    let combined = format!(
        "{} {}",
        product_name.to_ascii_lowercase(),
        sys_vendor.to_ascii_lowercase()
    );
    [
        "virtualbox",
        "innotek",
        "oracle",
        "qemu",
        "kvm",
        "bochs",
        "vmware",
        "parallels",
        "xen",
        "hyper-v",
        "virtual machine",
        "openstack",
    ]
    .iter()
    .any(|needle| combined.contains(needle))
}

/// Detects whether the current host is running inside a virtual machine
/// (VirtualBox, QEMU/KVM, VMware, etc.) using DMI sysfs nodes and `systemd-detect-virt`.
pub fn detect_virtual_machine() -> bool {
    let product = std::fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default();
    let vendor = std::fs::read_to_string("/sys/class/dmi/id/sys_vendor").unwrap_or_default();
    if is_virtual_machine_hint(&product, &vendor) {
        return true;
    }
    Command::new("systemd-detect-virt")
        .arg("--quiet")
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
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
            target_disk: "/dev/sda".into(),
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
    /// Builds an [`InstallConfig`] tailored to the detected host hardware:
    /// - Selects the first non-removable disk (falling back to `/dev/sda`).
    /// - Inside VirtualBox / QEMU / KVM / VMware VMs, automatically defaults to
    ///   [`GpuStack::VmVirtio`] (Mesa) with `install_nvidia = false` so `pacstrap`
    ///   never fails trying to build NVIDIA kernel modules inside a VM.
    pub fn for_host_environment(disks: &[BlockDevice], in_vm: bool) -> Self {
        let mut cfg = Self::default();
        if let Some(preferred) = disks
            .iter()
            .find(|d| !d.is_removable())
            .or_else(|| disks.first())
        {
            cfg.target_disk = preferred.dev_path();
            cfg.ssd_optimizations = preferred.is_ssd_like();
        }
        if in_vm {
            cfg.gpu_stack = GpuStack::VmVirtio;
            cfg.install_nvidia = false;
        }
        cfg
    }

    /// Probes the live host environment (VM detection + discovered disks) to choose safe defaults.
    pub fn for_detected_host(disks: &[BlockDevice]) -> Self {
        Self::for_host_environment(disks, detect_virtual_machine())
    }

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
            nvidia_modeset: self.install_nvidia && self.gpu_stack.is_nvidia(),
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
        "dbus",
        "xorg-xwayland",
        "wayland",
        "hyprland",
        "xdg-desktop-portal",
        "xdg-desktop-portal-hyprland",
        "xdg-desktop-portal-gtk",
        "mesa",
        "lib32-mesa",
        "vulkan-icd-loader",
        "lib32-vulkan-icd-loader",
        "firefox",
        "steam",
        "ffmpeg",
        "terminus-font",
        "noto-fonts",
        "ttf-liberation",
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

    if cfg.install_nvidia && cfg.gpu_stack.is_nvidia() {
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
        BootloaderKind::SystemdBoot => {
            "bootctl install || bootctl install --no-variables".to_string()
        }
        BootloaderKind::Grub2 => {
            "(grub-install --target=x86_64-efi --efi-directory=/boot --bootloader-id=FURRYTIES || \
              grub-install --target=x86_64-efi --efi-directory=/boot --bootloader-id=FURRYTIES --removable) && \
             grub-mkconfig -o /boot/grub/grub.cfg"
                .to_string()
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
         hwclock --systohc || true\n\
         grep -q '^{locale} UTF-8' /etc/locale.gen || echo '{locale} UTF-8' >> /etc/locale.gen\n\
         locale-gen\n\
         printf 'LANG={locale}\\nLC_COLLATE=C\\n' > /etc/locale.conf\n\
         printf 'KEYMAP={keymap}\\nFONT=ter-v16n\\n' > /etc/vconsole.conf\n\
         printf 'XKB_DEFAULT_LAYOUT={xkb_layout}\\nXKB_DEFAULT_VARIANT={xkb_variant}\\nMOZ_ENABLE_WAYLAND=1\\nGDK_BACKEND=wayland,x11,*\\nQT_QPA_PLATFORM=wayland;xcb\\nSDL_VIDEODRIVER=wayland\\nELECTRON_OZONE_PLATFORM_HINT=auto\\n' >> /etc/environment\n\
         echo '{host}' > /etc/hostname\n\
         sed -i 's|^HOOKS=.*|{hooks}|' /etc/mkinitcpio.conf\n\
         mkinitcpio -P\n\
         EXTRA_GROUPS=\"\"\n\
         for g in wheel video audio input seat docker; do\n\
           if getent group \"$g\" >/dev/null 2>&1; then EXTRA_GROUPS=\"${{EXTRA_GROUPS:+${{EXTRA_GROUPS}},}}${{g}}\"; fi\n\
         done\n\
         if ! id -u {user} >/dev/null 2>&1; then\n\
           useradd -m ${{EXTRA_GROUPS:+-G \"$EXTRA_GROUPS\"}} -s /bin/bash {user}\n\
           echo '{user}:{user}' | chpasswd\n\
         fi\n\
         mkdir -p /home/{user}/.config/furryties /home/{user}/.config/hypr /home/{user}/.config/matugen\n\
         if [ -d /etc/skel/.config/furryties ]; then cp -a /etc/skel/.config/furryties/. /home/{user}/.config/furryties/; fi\n\
         if [ -d /etc/skel/.config/hypr ]; then cp -a /etc/skel/.config/hypr/. /home/{user}/.config/hypr/; fi\n\
         if [ -d /etc/skel/.config/matugen ]; then cp -a /etc/skel/.config/matugen/. /home/{user}/.config/matugen/; fi\n\
         if [ -f /etc/skel/.bash_profile ]; then cp -a /etc/skel/.bash_profile /home/{user}/.bash_profile; fi\n\
         chown -R {user}:{user} /home/{user}\n\
         echo '%wheel ALL=(ALL:ALL) NOPASSWD: ALL' > /etc/sudoers.d/10-wheel\n\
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

/// Active fallback Arch Linux mirrors written automatically when `/etc/pacman.d/mirrorlist`
/// is missing or contains only commented-out `#Server = ...` lines.
pub const DEFAULT_ARCH_MIRRORS: &[&str] = &[
    "https://geo.mirror.pkgbuild.com/$repo/os/$arch",
    "https://mirror.init7.net/archlinux/$repo/os/$arch",
    "https://pkg.adfinis-on-exoscale.ch/archlinux/$repo/os/$arch",
];

/// Returns `true` if `mirrorlist_content` contains at least one uncommented `Server = <url>` entry.
pub fn mirrorlist_has_active_server(mirrorlist_content: &str) -> bool {
    mirrorlist_content.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return false;
        }
        trimmed
            .strip_prefix("Server")
            .map(|rest| {
                let rest = rest.trim_start();
                rest.starts_with('=') && !rest[1..].trim().is_empty()
            })
            .unwrap_or(false)
    })
}

/// Renders a ready-to-use Arch Linux `/etc/pacman.d/mirrorlist` with active HTTPS mirrors.
pub fn render_default_mirrorlist() -> String {
    let mut out = String::from(
        "##\n## Arch Linux repository mirrorlist — Provisioned by furryties-setup\n##\n",
    );
    for mirror in DEFAULT_ARCH_MIRRORS {
        out.push_str("Server = ");
        out.push_str(mirror);
        out.push('\n');
    }
    out
}

/// Generates a POSIX shell command verifying that `mirrorlist_path` contains at least one
/// uncommented `Server = ...` entry, writing [`DEFAULT_ARCH_MIRRORS`] automatically if none exist.
/// Uses single-quoted strings so `$repo` and `$arch` are preserved literally under `set -u`.
pub fn ensure_mirrorlist_cmd(mirrorlist_path: &str) -> String {
    let server_lines = DEFAULT_ARCH_MIRRORS
        .iter()
        .map(|url| format!("'Server = {url}'"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "mkdir -p \"$(dirname '{p}')\" && \
         if ! grep -Eq '^[[:space:]]*Server[[:space:]]*=' '{p}' 2>/dev/null; then \
           printf '%s\\n' '## Arch Linux repository mirrorlist (furryties-setup fallback)' {lines} > '{p}'; \
         fi",
        p = mirrorlist_path,
        lines = server_lines
    )
}

/// Generates a POSIX shell command ensuring `NetworkManager` is started and DNS resolution
/// for `geo.mirror.pkgbuild.com` succeeds (waiting up to 20s, writing fallback DNS servers
/// `1.1.1.1` / `9.9.9.9` if `/etc/resolv.conf` lacks an active nameserver).
pub fn ensure_network_and_dns_cmd() -> &'static str {
    "systemctl is-active --quiet NetworkManager || systemctl start NetworkManager || true; \
     _dns_ok=0; \
     for _i in $(seq 1 20); do \
       if getent hosts geo.mirror.pkgbuild.com >/dev/null 2>&1; then _dns_ok=1; break; fi; \
       if [ \"$_i\" -eq 5 ] && ! grep -Eq '^[[:space:]]*nameserver[[:space:]]+' /etc/resolv.conf 2>/dev/null; then \
         printf 'nameserver 1.1.1.1\\nnameserver 9.9.9.9\\n' > /etc/resolv.conf; \
       fi; \
       sleep 1; \
     done; \
     if [ \"$_dns_ok\" -ne 1 ]; then \
       printf 'nameserver 1.1.1.1\\nnameserver 9.9.9.9\\n' > /etc/resolv.conf; \
       getent hosts geo.mirror.pkgbuild.com >/dev/null 2>&1 || { \
         echo 'ERROR: Network/DNS unavailable — cannot resolve geo.mirror.pkgbuild.com. Check VM network adapter or NetworkManager.' >&2; \
         exit 1; \
       }; \
     fi"
}

/// Generates a POSIX shell command initializing the pacman keyring if `/etc/pacman.d/gnupg/trustdb.gpg`
/// or `pubring.gpg` is missing.
pub fn ensure_pacman_keyring_cmd() -> &'static str {
    "if [ ! -f /etc/pacman.d/gnupg/trustdb.gpg ] || [ ! -f /etc/pacman.d/gnupg/pubring.gpg ]; then \
       pacman-key --init && pacman-key --populate archlinux; \
     fi"
}

/// Generates a POSIX shell command guaranteeing `pacstrap` (`arch-install-scripts`) is installed
/// before attempting to bootstrap `/mnt`.
pub fn ensure_pacstrap_installed_cmd() -> &'static str {
    "command -v pacstrap >/dev/null 2>&1 || pacman -S --noconfirm arch-install-scripts"
}

/// Generates a POSIX shell command copying the active live `/etc/pacman.d/mirrorlist`
/// into `/mnt/etc/pacman.d/mirrorlist` after `pacstrap`.
pub fn copy_mirrorlist_to_target_cmd() -> &'static str {
    "mkdir -p /mnt/etc/pacman.d && cp -a /etc/pacman.d/mirrorlist /mnt/etc/pacman.d/mirrorlist"
}

/// Generates a POSIX shell command ensuring `[multilib]` with `Include = /etc/pacman.d/mirrorlist`
/// is uncommented (or appended if absent) in `pacman_conf_path`.
pub fn enable_multilib_cmd(pacman_conf_path: &str) -> String {
    format!(
        "if [ -f {p} ]; then \
         sed -i '/^#\\[multilib\\]$/{{N;s|^#\\[multilib\\]\\n#Include = /etc/pacman.d/mirrorlist$|[multilib]\\nInclude = /etc/pacman.d/mirrorlist|}}' {p}; \
         grep -q '^\\[multilib\\]$' {p} || printf '\\n[multilib]\\nInclude = /etc/pacman.d/mirrorlist\\n' >> {p}; \
         fi",
        p = pacman_conf_path
    )
}

/// Renders `/etc/systemd/system/getty@tty1.service.d/autologin.conf` for `username`.
pub fn render_tty1_autologin_conf(username: &str) -> String {
    format!(
        "[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin {username} %I $TERM\n"
    )
}

/// Renders the installed system's `.bash_profile` so booting the installed OS on `tty1`
/// automatically starts `furryties-session` with VM software-GL detection.
pub fn render_installed_bash_profile() -> &'static str {
    "# ~/.bash_profile — FurrytiesOS Installed System Automatic Graphical Session Launcher\n\
[[ -f ~/.bashrc ]] && . ~/.bashrc\n\
if [[ -z \"${DISPLAY:-}\" && -z \"${WAYLAND_DISPLAY:-}\" && \"$(tty 2>/dev/null || true)\" == \"/dev/tty1\" ]]; then\n\
    if [[ -r /usr/local/bin/furryties-session-env.sh ]]; then\n\
        source /usr/local/bin/furryties-session-env.sh\n\
    else\n\
        export XDG_RUNTIME_DIR=\"${XDG_RUNTIME_DIR:-/run/user/$(id -u)}\"\n\
        mkdir -p \"$XDG_RUNTIME_DIR\"\n\
        chmod 700 \"$XDG_RUNTIME_DIR\"\n\
        _use_sw_gl=0\n\
        if [[ ! -e /dev/dri/renderD128 ]] || grep -qw \"nomodeset\" /proc/cmdline 2>/dev/null; then\n\
            _use_sw_gl=1\n\
        elif command -v systemd-detect-virt >/dev/null 2>&1 && systemd-detect-virt --quiet; then\n\
            _drm_driver=\"\"\n\
            for _card in /sys/class/drm/card*/device/uevent; do\n\
                if [[ -r \"$_card\" ]]; then\n\
                    _drm_driver=\"$(grep -m1 '^DRIVER=' \"$_card\" 2>/dev/null | cut -d= -f2 || true)\"\n\
                    [[ -n \"$_drm_driver\" ]] && break\n\
                fi\n\
            done\n\
            case \"$_drm_driver\" in\n\
                virtio_gpu|amdgpu|i915|xe|nouveau|nvidia) ;;\n\
                *) _use_sw_gl=1 ;;\n\
            esac\n\
        fi\n\
        if [[ \"$_use_sw_gl\" -eq 1 ]]; then\n\
            export WLR_NO_HARDWARE_CURSORS=1\n\
            export LIBGL_ALWAYS_SOFTWARE=1\n\
            export WLR_RENDERER_ALLOW_SOFTWARE=1\n\
            export GALLIUM_DRIVER=llvmpipe\n\
        fi\n\
    fi\n\
    if [[ -x /usr/local/bin/furryties-session ]]; then\n\
        exec /usr/local/bin/furryties-session\n\
    fi\n\
fi\n"
}

/// Renders the canonical `/etc/skel/.config/furryties/theme.toml` defaulting to `furryties-03.mp4`.
pub fn render_default_theme_toml() -> &'static str {
    "# FurrytiesOS Default Theme & Dynamic Matugen Configuration (\"Furryties Lulu Pastel\")\n\
wallpaper = \"/usr/share/backgrounds/furryties/furryties-03.mp4\"\n\
seed_hex = \"#E8A2B8\"\n\
wallpaper_dir = \"/usr/share/backgrounds/furryties\"\n\
wallpaper_mode = \"video\"\n\
loop_video = true\n\
video_fps = 30\n\
dark_mode = true\n\
extract_seed_from_wallpaper = true\n\
fit = \"fill\"\n"
}

/// Renders the canonical `furrytiesd.service` systemd unit installed under `/mnt/etc/systemd/system/`.
pub fn render_furrytiesd_service() -> &'static str {
    "[Unit]\n\
Description=FurrytiesOS System Daemon (Telemetry, Profiles, Matugen, IPC)\n\
After=network.target dbus.service\n\
\n\
[Service]\n\
Type=simple\n\
ExecStart=/usr/local/bin/furrytiesd\n\
Restart=on-failure\n\
RestartSec=2\n\
RuntimeDirectory=furryties\n\
RuntimeDirectoryMode=0755\n\
Environment=RUST_LOG=info\n\
Environment=FURRYTIES_DAEMON_SOCK=/run/furrytiesd.sock\n\
\n\
[Install]\n\
WantedBy=multi-user.target\n"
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
    let efi_label_id = format!("LABEL={EFI_VOLUME_LABEL}");
    let fstab = generate_fstab(
        &root_id,
        &efi_label_id,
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
    ProvisionFurryties,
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

    // Phase 2: Ensure Network/DNS, active Arch mirrors, GPG keyring, [multilib], and pacstrap
    let net_cmd = ensure_network_and_dns_cmd();
    executor.run_shell(net_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: net_cmd.into(),
        dry_run,
    });

    let mirrorlist_cmd = ensure_mirrorlist_cmd("/etc/pacman.d/mirrorlist");
    executor.run_shell(&mirrorlist_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: mirrorlist_cmd,
        dry_run,
    });

    let keyring_cmd = ensure_pacman_keyring_cmd();
    executor.run_shell(keyring_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: keyring_cmd.into(),
        dry_run,
    });

    let live_multilib_cmd = format!("{} && pacman -Sy --noconfirm", enable_multilib_cmd("/etc/pacman.conf"));
    executor.run_shell(&live_multilib_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: live_multilib_cmd,
        dry_run,
    });

    let ensure_pacstrap_cmd = ensure_pacstrap_installed_cmd();
    executor.run_shell(ensure_pacstrap_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: ensure_pacstrap_cmd.into(),
        dry_run,
    });

    let pacstrap_cmd = format!("pacstrap -K /mnt {}", plan.packages.join(" "));
    executor.run_shell(&pacstrap_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::Pacstrap,
        description: pacstrap_cmd,
        dry_run,
    });

    // Phase 3: System configuration files under /mnt/etc (mirrorlist, [multilib], fstab, locale)
    let copy_mirrors_cmd = copy_mirrorlist_to_target_cmd();
    executor.run_shell(copy_mirrors_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::SystemConfig,
        description: copy_mirrors_cmd.into(),
        dry_run,
    });

    let target_multilib_cmd = enable_multilib_cmd("/mnt/etc/pacman.conf");
    executor.run_shell(&target_multilib_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::SystemConfig,
        description: target_multilib_cmd,
        dry_run,
    });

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

    // Phase 5: Provision FurrytiesOS binaries, wallpapers, configs, systemd service, and tty1 autologin into /mnt
    let provision_cmds = [
        "mkdir -p /mnt/usr/local/bin && cp -a /usr/local/bin/furryties* /mnt/usr/local/bin/ && chmod 755 /mnt/usr/local/bin/furryties*",
        "mkdir -p /mnt/usr/share/backgrounds/furryties && if [ -d /usr/share/backgrounds/furryties ]; then cp -a /usr/share/backgrounds/furryties/. /mnt/usr/share/backgrounds/furryties/; fi",
        "mkdir -p /mnt/etc/skel/.config/furryties && if [ -d /etc/skel/.config/furryties ]; then cp -a /etc/skel/.config/furryties/. /mnt/etc/skel/.config/furryties/; fi",
        "mkdir -p /mnt/etc/skel/.config/hypr && if [ -d /etc/skel/.config/hypr ]; then cp -a /etc/skel/.config/hypr/. /mnt/etc/skel/.config/hypr/; fi",
        "mkdir -p /mnt/etc/skel/.config/matugen && if [ -d /etc/skel/.config/matugen ]; then cp -a /etc/skel/.config/matugen/. /mnt/etc/skel/.config/matugen/; fi",
        "mkdir -p /mnt/etc/systemd/system && if [ -f /etc/systemd/system/furrytiesd.service ]; then cp -a /etc/systemd/system/furrytiesd.service /mnt/etc/systemd/system/furrytiesd.service; fi",
    ];
    for cmd in provision_cmds {
        executor.run_shell(cmd)?;
        logs.push(InstallStepLog {
            phase: InstallPhase::ProvisionFurryties,
            description: cmd.into(),
            dry_run,
        });
    }

    // Ensure canonical furrytiesd.service, theme.toml (furryties-03.mp4), tty1 autologin, and .bash_profile exist in /mnt
    let autologin_conf = render_tty1_autologin_conf(&plan.config.username);
    let provisioned_files = [
        (
            Path::new("/mnt/etc/systemd/system/furrytiesd.service"),
            render_furrytiesd_service(),
        ),
        (
            Path::new("/mnt/etc/skel/.config/furryties/theme.toml"),
            render_default_theme_toml(),
        ),
        (
            Path::new("/mnt/etc/skel/.bash_profile"),
            render_installed_bash_profile(),
        ),
        (
            Path::new("/mnt/etc/systemd/system/getty@tty1.service.d/autologin.conf"),
            autologin_conf.as_str(),
        ),
    ];
    for (path, content) in provisioned_files {
        executor.write_file(path, content)?;
        logs.push(InstallStepLog {
            phase: InstallPhase::ProvisionFurryties,
            description: format!("write {}", path.display()),
            dry_run,
        });
    }

    // Phase 6: Write & execute chroot finalization script, then cleanly unmount /mnt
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

    let unmount_cmd =
        "sync && (swapoff /mnt/swap/swapfile 2>/dev/null || true) && (umount -R /mnt 2>/dev/null || umount -R -l /mnt 2>/dev/null || true)";
    executor.run_shell(unmount_cmd)?;
    logs.push(InstallStepLog {
        phase: InstallPhase::ChrootFinalize,
        description: unmount_cmd.into(),
        dry_run,
    });

    Ok(logs)
}
