//! Arch Linux installation planner: `pacstrap`, `fr_CH.UTF-8` locale, `ch-fr` keymap,
//! `systemd-boot`, and modular NVIDIA RTX / Gaming / Dev-AI package stacks.

/// User-selected installation configuration.
#[derive(Debug, Clone)]
pub struct InstallConfig {
    pub target_disk: String,
    pub hostname: String,
    pub username: String,
    pub locale: String,
    pub keymap: String,
    pub timezone: String,
    pub install_nvidia: bool,
    pub install_gaming: bool,
    pub install_dev_ai: bool,
}

impl Default for InstallConfig {
    fn default() -> Self {
        Self {
            target_disk: "/dev/vda".into(),
            hostname: "onyx".into(),
            username: "onyx".into(),
            locale: "fr_CH.UTF-8".into(),
            keymap: "fr_CH".into(),
            timezone: "Europe/Zurich".into(),
            install_nvidia: true,
            install_gaming: true,
            install_dev_ai: true,
        }
    }
}

/// Computes the complete `pacstrap` package list for `cfg`.
pub fn resolve_packages(cfg: &InstallConfig) -> Vec<&'static str> {
    let mut pkgs = vec![
        "base",
        "linux",
        "linux-firmware",
        "btrfs-progs",
        "networkmanager",
        "bluez",
        "bluez-utils",
        "pipewire",
        "pipewire-pulse",
        "wireplumber",
        "sudo",
        "seatd",
        "xorg-xwayland",
        "wayland",
        "mesa",
        "vulkan-icd-loader",
    ];

    if cfg.install_nvidia {
        pkgs.extend(["nvidia-dkms", "nvidia-utils", "lib32-nvidia-utils", "egl-wayland"]);
    }
    if cfg.install_gaming {
        pkgs.extend(["steam", "gamemode", "mangohud", "wine-staging"]);
    }
    if cfg.install_dev_ai {
        pkgs.extend(["git", "docker", "ollama", "code", "rustup", "base-devel"]);
    }
    pkgs
}

/// Generates post-`pacstrap` chroot configuration commands (`systemd-boot`,
/// `fr_CH.UTF-8` locale, `ch-fr` vconsole, user + sudoers, `onyxd.service`).
pub fn build_chroot_script(cfg: &InstallConfig) -> String {
    format!(
        "set -euo pipefail\n\
         ln -sf /usr/share/zoneinfo/{tz} /etc/localtime\n\
         hwclock --systohc\n\
         echo '{locale} UTF-8' >> /etc/locale.gen\n\
         locale-gen\n\
         echo 'LANG={locale}' > /etc/locale.conf\n\
         echo 'KEYMAP={keymap}' > /etc/vconsole.conf\n\
         echo '{host}' > /etc/hostname\n\
         useradd -m -G wheel,video,audio,seat,docker {user} || true\n\
         echo '%wheel ALL=(ALL:ALL) ALL' > /etc/sudoers.d/10-wheel\n\
         bootctl install\n\
         systemctl enable NetworkManager bluetooth seatd onyxd\n",
        tz = cfg.timezone,
        locale = cfg.locale,
        keymap = cfg.keymap,
        host = cfg.hostname,
        user = cfg.username,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_modular_package_stacks() {
        let cfg = InstallConfig::default();
        let pkgs = resolve_packages(&cfg);
        assert!(pkgs.contains(&"nvidia-dkms"));
        assert!(pkgs.contains(&"steam"));
        assert!(pkgs.contains(&"ollama"));
        let script = build_chroot_script(&cfg);
        assert!(script.contains("KEYMAP=fr_CH"));
        assert!(script.contains("bootctl install"));
    }
}
