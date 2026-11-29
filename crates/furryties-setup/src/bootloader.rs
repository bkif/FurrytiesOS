//! Bootloader configuration generator (`systemd-boot` and `GRUB2`) with
//! LUKS2 `cryptdevice`, Btrfs `rootflags=subvol=@`, NVIDIA DRM modeset, and CPU microcode.

use serde::{Deserialize, Serialize};

/// Supported UEFI bootloaders in FurrytiesOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BootloaderKind {
    #[default]
    SystemdBoot,
    Grub2,
}

impl BootloaderKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SystemdBoot => "systemd-boot (UEFI native)",
            Self::Grub2 => "GRUB2 (UEFI + Btrfs snapshot menu)",
        }
    }
}

/// CPU vendor microcode initrd selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CpuMicrocode {
    Intel,
    Amd,
    #[default]
    Auto,
    None,
}

impl CpuMicrocode {
    pub fn initrd_image(self) -> Option<&'static str> {
        match self {
            Self::Intel => Some("/intel-ucode.img"),
            Self::Amd => Some("/amd-ucode.img"),
            Self::Auto => detect_host_microcode().initrd_image(),
            Self::None => None,
        }
    }

    pub fn package_name(self) -> Option<&'static str> {
        match self {
            Self::Intel => Some("intel-ucode"),
            Self::Amd => Some("amd-ucode"),
            Self::Auto => detect_host_microcode().package_name(),
            Self::None => None,
        }
    }
}

/// Detects host CPU vendor from `/proc/cpuinfo` when `CpuMicrocode::Auto` is chosen.
pub fn detect_host_microcode() -> CpuMicrocode {
    let raw = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    if raw.contains("AuthenticAMD") {
        CpuMicrocode::Amd
    } else if raw.contains("GenuineIntel") {
        CpuMicrocode::Intel
    } else {
        CpuMicrocode::None
    }
}

/// Parameters controlling kernel command line and boot entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootSpec {
    pub bootloader: BootloaderKind,
    pub kernel_package: String,
    pub root_part_uuid_placeholder: String,
    pub enable_luks2: bool,
    pub luks_mapper_name: String,
    pub nvidia_modeset: bool,
    pub use_zram: bool,
    pub microcode: CpuMicrocode,
    pub timeout_secs: u8,
}

impl Default for BootSpec {
    fn default() -> Self {
        Self {
            bootloader: BootloaderKind::SystemdBoot,
            kernel_package: "linux".into(),
            root_part_uuid_placeholder: "LABEL=FURRYTIES_ROOT".into(),
            enable_luks2: false,
            luks_mapper_name: "furryties_crypt".into(),
            nvidia_modeset: true,
            use_zram: true,
            microcode: CpuMicrocode::Auto,
            timeout_secs: 3,
        }
    }
}

/// Builds the Linux kernel command-line `options` string.
pub fn build_kernel_cmdline(spec: &BootSpec) -> String {
    let mut args = Vec::new();
    if spec.enable_luks2 {
        args.push(format!(
            "cryptdevice=LABEL=FURRYTIES_LUKS:{}:allow-discards",
            spec.luks_mapper_name
        ));
        args.push(format!("root=/dev/mapper/{}", spec.luks_mapper_name));
    } else {
        args.push(format!("root={}", spec.root_part_uuid_placeholder));
    }
    args.push("rootflags=subvol=@".into());
    args.push("rw".into());
    args.push("quiet".into());
    args.push("splash".into());
    if spec.nvidia_modeset {
        args.push("nvidia_drm.modeset=1".into());
        args.push("nvidia_drm.fbdev=1".into());
    }
    if spec.use_zram {
        args.push("zswap.enabled=0".into());
    }
    args.join(" ")
}

/// Generates `/boot/loader/loader.conf` for `systemd-boot`.
pub fn generate_systemd_boot_loader_conf(timeout_secs: u8) -> String {
    format!(
        "default  furryties.conf\n\
         timeout  {timeout_secs}\n\
         console-mode max\n\
         editor   no\n"
    )
}

/// Generates primary & fallback `/boot/loader/entries/furryties*.conf` files.
pub fn generate_systemd_boot_entries(spec: &BootSpec) -> (String, String) {
    let cmdline = build_kernel_cmdline(spec);
    let ucode_line = spec
        .microcode
        .initrd_image()
        .map(|img| format!("initrd  {img}\n"))
        .unwrap_or_default();

    let primary = format!(
        "title   FurrytiesOS ({kernel})\n\
         linux   /vmlinuz-{kernel}\n\
         {ucode_line}\
         initrd  /initramfs-{kernel}.img\n\
         options {cmdline}\n",
        kernel = spec.kernel_package
    );
    let fallback = format!(
        "title   FurrytiesOS ({kernel} fallback)\n\
         linux   /vmlinuz-{kernel}\n\
         {ucode_line}\
         initrd  /initramfs-{kernel}-fallback.img\n\
         options {cmdline}\n",
        kernel = spec.kernel_package
    );
    (primary, fallback)
}

/// Generates `/etc/default/grub` snippet when `BootloaderKind::Grub2` is selected.
pub fn generate_grub_defaults(spec: &BootSpec) -> String {
    let cmdline = build_kernel_cmdline(spec);
    format!(
        "# Generated by furryties-setup\n\
         GRUB_DEFAULT=0\n\
         GRUB_TIMEOUT={}\n\
         GRUB_DISTRIBUTOR=\"FurrytiesOS\"\n\
         GRUB_CMDLINE_LINUX_DEFAULT=\"{cmdline}\"\n\
         GRUB_CMDLINE_LINUX=\"\"\n\
         GRUB_ENABLE_CRYPTODISK={}\n",
        spec.timeout_secs,
        if spec.enable_luks2 { "y" } else { "n" }
    )
}

/// Generates `/etc/mkinitcpio.conf` HOOKS line suitable for LUKS2 + Btrfs + Wayland KMS.
pub fn generate_mkinitcpio_hooks(enable_luks2: bool) -> String {
    if enable_luks2 {
        "HOOKS=(base udev autodetect microcode modconf kms keyboard keymap consolefont block encrypt btrfs filesystems fsck)".into()
    } else {
        "HOOKS=(base udev autodetect microcode modconf kms keyboard keymap consolefont block btrfs filesystems fsck)".into()
    }
}
