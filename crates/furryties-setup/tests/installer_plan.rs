//! Integration tests for `furryties-setup`: lsblk parsing, LUKS2+Btrfs subvolume plans,
//! fstab, systemd-boot/GRUB2 entries, Swiss-French presets, pre-flight validation,
//! and headless TUI WizardState transitions.

use crossterm::event::KeyCode;
use furryties_setup::bootloader::{
    build_kernel_cmdline, generate_grub_defaults, generate_mkinitcpio_hooks,
    generate_systemd_boot_entries, generate_systemd_boot_loader_conf, BootloaderKind, CpuMicrocode,
};
use furryties_setup::btrfs::{generate_fstab, BtrfsLayout};
use furryties_setup::disk::{
    build_partition_plan, execute_plan, parse_human_size_gib, parse_lsblk_json,
    resolve_partition_paths, StorageTransport, SwapMode, EFI_VOLUME_LABEL, FAT32_MAX_LABEL_LEN,
};
use furryties_setup::install::{
    build_full_installation_plan, execute_installation_plan, DryRunInstallExecutor, GpuStack,
    InstallConfig, InstallPhase, KernelFlavor,
};
use furryties_setup::locale::{default_swiss_french_preset, regional_presets};
use furryties_setup::tui::{WizardState, WizardStep};
use furryties_setup::validate::validate_install_config;

#[test]
fn lsblk_parsing_nvme_luks2_and_btrfs_subvolumes() {
    let json = r#"{
        "blockdevices": [
            {"name":"nvme0n1","size":"512G","model":"Samsung 990 PRO","type":"disk","tran":"nvme","rota":false,"rm":false},
            {"name":"sda","size":"16G","model":"USB Flash","type":"disk","tran":"usb","rota":false,"rm":true},
            {"name":"nvme0n1p1","size":"1G","type":"part"}
        ]
    }"#;
    let disks = parse_lsblk_json(json);
    assert_eq!(disks.len(), 2);
    assert_eq!(disks[0].transport(), StorageTransport::Nvme);
    assert!(disks[0].is_ssd_like());
    assert!(!disks[0].is_removable());
    assert!((disks[0].size_gib().unwrap() - 512.0).abs() < 0.01);
    assert!(disks[1].is_removable());
    assert!((parse_human_size_gib("1.5T").unwrap() - 1536.0).abs() < 0.01);

    let paths = resolve_partition_paths("/dev/nvme0n1", true, "furryties_crypt");
    assert_eq!(paths.efi_part, "/dev/nvme0n1p1");
    assert_eq!(paths.root_part, "/dev/nvme0n1p2");
    assert_eq!(paths.root_fs_device, "/dev/mapper/furryties_crypt");

    let plan = build_partition_plan("/dev/nvme0n1");
    assert!(plan.iter().any(|c| c.contains("subvol=@home")));
    assert!(plan.iter().any(|c| c.contains("subvol=@snapshots")));

    let dry_log = execute_plan(&plan, true).unwrap();
    assert_eq!(dry_log.len(), plan.len());
    assert!(dry_log[0].starts_with("[DRY-RUN]"));
}

#[test]
fn full_luks2_bootloader_fstab_and_swiss_french_plan() {
    let mut cfg = InstallConfig::default();
    assert_eq!(cfg.locale, "fr_CH.UTF-8");
    assert_eq!(cfg.xkb_layout, "ch");
    assert_eq!(cfg.xkb_variant, "fr");
    assert_eq!(default_swiss_french_preset().timezone, "Europe/Zurich");
    assert!(regional_presets().len() >= 5);

    cfg.target_disk = "/dev/nvme0n1".into();
    cfg.enable_luks2 = true;
    cfg.bootloader = BootloaderKind::Grub2;
    cfg.microcode = CpuMicrocode::Amd;
    cfg.kernel = KernelFlavor::LinuxZen;
    cfg.swap_mode = SwapMode::BtrfsSwapfile;
    cfg.gpu_stack = GpuStack::NvidiaOpen;

    let plan = build_full_installation_plan(&cfg);
    assert!(plan.partition_commands.iter().any(|c| c.contains("cryptsetup luksFormat")));
    assert!(plan.partition_commands.iter().any(|c| c.contains("mkswapfile")));
    assert!(plan.packages.contains(&"cryptsetup".to_string()));
    assert!(plan.packages.contains(&"ffmpeg".to_string()));
    assert!(plan.packages.contains(&"nvidia-open-dkms".to_string()));
    assert!(plan.packages.contains(&"grub-btrfs".to_string()));
    assert!(plan.mkinitcpio_hooks.contains("encrypt btrfs"));
    assert!(plan.fstab.contains("/swap/swapfile"));
    assert!(plan.grub_defaults.as_deref().unwrap().contains("GRUB_ENABLE_CRYPTODISK=y"));
    assert!(plan.chroot_script.contains("KEYMAP=fr_CH"));

    let spec = cfg.boot_spec();
    let cmdline = build_kernel_cmdline(&spec);
    assert!(cmdline.contains("cryptdevice=LABEL=FURRYTIES_LUKS:furryties_crypt"));
    assert!(cmdline.contains("nvidia_drm.modeset=1"));
    let (primary, fallback) = generate_systemd_boot_entries(&spec);
    assert!(primary.contains("/amd-ucode.img"));
    assert!(fallback.contains("fallback.img"));
    assert!(generate_systemd_boot_loader_conf(3).contains("default  furryties.conf"));
    assert!(generate_grub_defaults(&spec).contains("FurrytiesOS"));
    assert!(generate_mkinitcpio_hooks(false).contains("btrfs"));

    let fstab_ssd = generate_fstab("LABEL=FURRYTIES_ROOT", "LABEL=FURRY_EFI", &BtrfsLayout::default(), true, false);
    assert!(fstab_ssd.contains("discard=async"));
    assert!(fstab_ssd.contains("LABEL=FURRY_EFI"));
}

#[test]
fn preflight_validation_and_headless_wizard_flow() {
    let json = r#"{"blockdevices":[{"name":"vda","size":"64G","model":"VirtIO","type":"disk","tran":"virtio","rota":false,"rm":false},{"name":"sdb","size":"8G","model":"Tiny USB","type":"disk","tran":"usb","rota":false,"rm":true}]}"#;
    let disks = parse_lsblk_json(json);

    let mut bad = InstallConfig::default();
    bad.target_disk = "/dev/sdb".into(); // too small + removable
    bad.hostname = "-bad host!".into();
    bad.username = "root".into();
    bad.enable_luks2 = true;
    bad.luks_passphrase_hint = Some("short".into());
    let rep = validate_install_config(&bad, &disks);
    assert!(!rep.is_valid());
    assert!(rep.errors.len() >= 4);
    assert!(!rep.warnings.is_empty());

    let mut wiz = WizardState::new(disks, true);
    assert_eq!(wiz.step, WizardStep::Welcome);
    wiz.handle_key(KeyCode::Enter);
    assert_eq!(wiz.step, WizardStep::DiskAndEncryption);
    wiz.handle_key(KeyCode::Char('e'));
    assert!(wiz.cfg.enable_luks2);
    wiz.handle_key(KeyCode::Enter);
    assert_eq!(wiz.step, WizardStep::LocaleAndIdentity);
    wiz.handle_key(KeyCode::Char('r'));
    assert_eq!(wiz.cfg.locale, "de_CH.UTF-8");
    wiz.handle_key(KeyCode::Enter);
    assert_eq!(wiz.step, WizardStep::StacksAndKernel);
    wiz.handle_key(KeyCode::Char('k'));
    assert_eq!(wiz.cfg.kernel, KernelFlavor::Linux);
    wiz.handle_key(KeyCode::Enter);
    assert_eq!(wiz.step, WizardStep::ValidationAndSummary);
    wiz.handle_key(KeyCode::Enter);
    assert!(wiz.finished);
}

#[test]
fn execute_installation_plan_runs_all_phases_for_systemd_boot_and_grub2() {
    // 1. systemd-boot default flow
    let cfg = InstallConfig::default();
    let plan = build_full_installation_plan(&cfg);
    let exec = DryRunInstallExecutor::default();
    let logs = execute_installation_plan(&plan, &exec).expect("dry-run systemd-boot");

    assert!(logs.iter().all(|l| l.dry_run));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::PartitionAndMount));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("pacstrap -K /mnt") && l.description.contains("ffmpeg")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::SystemConfig && l.description.contains("/mnt/etc/fstab")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::Bootloader && l.description.contains("/mnt/boot/loader/entries/furryties.conf")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ChrootFinalize && l.description.contains("arch-chroot /mnt")));

    let recorded_files = exec.recorded_files.lock().unwrap().clone();
    assert!(recorded_files.iter().any(|f| f == "/mnt/etc/fstab"));
    assert!(recorded_files.iter().any(|f| f == "/mnt/boot/loader/loader.conf"));
    assert!(recorded_files.iter().any(|f| f == "/mnt/root/furryties-chroot-install.sh"));

    // 2. GRUB2 + LUKS2 flow
    let mut grub_cfg = InstallConfig::default();
    grub_cfg.bootloader = BootloaderKind::Grub2;
    grub_cfg.enable_luks2 = true;
    let grub_plan = build_full_installation_plan(&grub_cfg);
    let grub_exec = DryRunInstallExecutor::default();
    let grub_logs = execute_installation_plan(&grub_plan, &grub_exec).expect("dry-run grub2");
    assert!(grub_logs.iter().any(|l| l.phase == InstallPhase::Bootloader && l.description.contains("/mnt/etc/default/grub")));

    // 3. Verify [multilib], FurrytiesOS provisioning into /mnt, and clean unmount steps
    assert!(logs.iter().any(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("[multilib]")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::SystemConfig && l.description.contains("/mnt/etc/pacman.conf")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ProvisionFurryties && l.description.contains("/usr/local/bin/furryties*")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ProvisionFurryties && l.description.contains("/usr/share/backgrounds/furryties")));
    assert!(recorded_files.iter().any(|f| f == "/mnt/etc/systemd/system/furrytiesd.service"));
    assert!(recorded_files.iter().any(|f| f == "/mnt/etc/skel/.config/furryties/theme.toml"));
    assert!(recorded_files.iter().any(|f| f == "/mnt/etc/skel/.bash_profile"));
    assert!(recorded_files.iter().any(|f| f == "/mnt/etc/systemd/system/getty@tty1.service.d/autologin.conf"));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ChrootFinalize && l.description.contains("umount -R /mnt")));
}

#[test]
fn vm_host_defaults_omit_nvidia_and_wizard_supports_boot_live_desktop() {
    use furryties_setup::install::is_virtual_machine_hint;

    assert!(is_virtual_machine_hint("VirtualBox", "innotek GmbH"));
    assert!(is_virtual_machine_hint("Standard PC (Q35 + ICH9, 2009)", "QEMU"));
    assert!(!is_virtual_machine_hint("ROG STRIX X670E", "ASUSTeK COMPUTER INC."));

    let json = r#"{"blockdevices":[{"name":"sda","size":"40G","model":"VBOX HARDDISK","type":"disk","tran":"sata","rota":false,"rm":false}]}"#;
    let disks = parse_lsblk_json(json);
    let vm_cfg = InstallConfig::for_host_environment(&disks, true);
    assert_eq!(vm_cfg.target_disk, "/dev/sda");
    assert_eq!(vm_cfg.gpu_stack, GpuStack::VmVirtio);
    assert!(!vm_cfg.install_nvidia);

    let vm_plan = build_full_installation_plan(&vm_cfg);
    assert!(vm_plan.packages.contains(&"mesa".to_string()));
    assert!(vm_plan.packages.contains(&"vulkan-icd-loader".to_string()));
    assert!(vm_plan.packages.contains(&"ffmpeg".to_string()));
    assert!(vm_plan.packages.contains(&"pipewire".to_string()));
    assert!(!vm_plan.packages.contains(&"nvidia-open-dkms".to_string()));
    assert!(!vm_plan.packages.contains(&"nvidia-dkms".to_string()));
    assert!(!vm_plan.packages.contains(&"nvidia-utils".to_string()));
    assert!(!vm_plan.packages.contains(&"lib32-nvidia-utils".to_string()));

    let mut wiz = WizardState::new(disks, false);
    assert!(!wiz.dry_run);
    wiz.handle_key(KeyCode::Char('l'));
    assert!(wiz.boot_live_desktop);
    assert!(!wiz.finished);
}

#[test]
fn fat32_efi_volume_labels_never_exceed_11_ascii_characters() {
    assert_eq!(EFI_VOLUME_LABEL, "FURRY_EFI");
    assert!(EFI_VOLUME_LABEL.len() <= FAT32_MAX_LABEL_LEN);
    assert!(EFI_VOLUME_LABEL.is_ascii());

    for disk in ["/dev/sda", "/dev/nvme0n1", "/dev/vda"] {
        let mut cfg = InstallConfig::default();
        cfg.target_disk = disk.into();
        let plan = build_full_installation_plan(&cfg);

        let mkfs_cmds: Vec<&String> = plan
            .partition_commands
            .iter()
            .filter(|cmd| cmd.contains("mkfs.fat"))
            .collect();
        assert!(!mkfs_cmds.is_empty(), "plan for {disk} must format EFI with mkfs.fat");

        for cmd in mkfs_cmds {
            let tokens: Vec<&str> = cmd.split_whitespace().collect();
            let flag_idx = tokens
                .iter()
                .position(|t| *t == "-n")
                .expect("mkfs.fat command must pass -n <LABEL>");
            let label = tokens
                .get(flag_idx + 1)
                .expect("mkfs.fat -n must be followed by a volume label");
            assert!(
                label.is_ascii() && label.len() <= FAT32_MAX_LABEL_LEN,
                "FAT32 label '{label}' in '{cmd}' exceeds {FAT32_MAX_LABEL_LEN}-char ASCII limit"
            );
            assert_eq!(*label, EFI_VOLUME_LABEL);
        }

        assert!(plan.fstab.contains(&format!("LABEL={EFI_VOLUME_LABEL}")));
        let boot_line = plan
            .fstab
            .lines()
            .find(|l| l.contains("/boot"))
            .expect("fstab must contain a /boot entry");
        let efi_fs = boot_line
            .split_whitespace()
            .next()
            .expect("fstab /boot entry must have a filesystem column");
        let fstab_label = efi_fs
            .strip_prefix("LABEL=")
            .expect("fstab /boot entry must mount by LABEL=");
        assert!(
            fstab_label.is_ascii() && fstab_label.len() <= FAT32_MAX_LABEL_LEN,
            "fstab EFI label '{fstab_label}' exceeds {FAT32_MAX_LABEL_LEN}-char FAT32 limit"
        );
    }
}

#[test]
fn mirrorlist_fallback_detection_and_target_provisioning() {
    use furryties_setup::install::{
        ensure_mirrorlist_cmd, mirrorlist_has_active_server, render_default_mirrorlist,
    };

    // All-commented archiso default mirrorlist must be flagged as inactive
    let commented_out = "\
## Arch Linux repository mirrorlist
## Worldwide
#Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch
# Server = https://mirror.init7.net/archlinux/$repo/os/$arch
";
    assert!(!mirrorlist_has_active_server(""));
    assert!(!mirrorlist_has_active_server(commented_out));

    // Rendered default mirrorlist must contain active HTTPS mirrors with literal $repo/$arch
    let rendered = render_default_mirrorlist();
    assert!(mirrorlist_has_active_server(&rendered));
    assert!(rendered.contains("Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch"));
    assert!(rendered.contains("Server = https://mirror.init7.net/archlinux/$repo/os/$arch"));
    assert!(rendered.contains("Server = https://pkg.adfinis-on-exoscale.ch/archlinux/$repo/os/$arch"));

    let fallback_cmd = ensure_mirrorlist_cmd("/etc/pacman.d/mirrorlist");
    assert!(fallback_cmd.contains("geo.mirror.pkgbuild.com/$repo/os/$arch"));
    assert!(fallback_cmd.contains("mirror.init7.net/archlinux/$repo/os/$arch"));
    assert!(fallback_cmd.contains("pkg.adfinis-on-exoscale.ch/archlinux/$repo/os/$arch"));

    // Verify execution order: mirrorlist fallback + pacman-key init -> pacman -Sy -> pacstrap -> copy to /mnt
    let cfg = InstallConfig::default();
    let plan = build_full_installation_plan(&cfg);
    let exec = DryRunInstallExecutor::default();
    let logs = execute_installation_plan(&plan, &exec).expect("dry-run mirrorlist flow");

    let mirror_idx = logs
        .iter()
        .position(|l| {
            l.phase == InstallPhase::Pacstrap
                && l.description.contains("/etc/pacman.d/mirrorlist")
                && l.description.contains("geo.mirror.pkgbuild.com")
        })
        .expect("mirrorlist validation/fallback must run in Pacstrap phase");
    let keyring_idx = logs
        .iter()
        .position(|l| {
            l.phase == InstallPhase::Pacstrap
                && l.description.contains("pacman-key --init")
                && l.description.contains("pacman-key --populate archlinux")
        })
        .expect("pacman-key guard must run in Pacstrap phase");
    let sync_idx = logs
        .iter()
        .position(|l| {
            l.phase == InstallPhase::Pacstrap && l.description.contains("pacman -Sy --noconfirm")
        })
        .expect("pacman -Sy must run in Pacstrap phase");
    let pacstrap_idx = logs
        .iter()
        .position(|l| {
            l.phase == InstallPhase::Pacstrap && l.description.contains("pacstrap -K /mnt")
        })
        .expect("pacstrap must run in Pacstrap phase");
    let target_mirror_idx = logs
        .iter()
        .position(|l| {
            l.phase == InstallPhase::SystemConfig
                && l.description.contains("/mnt/etc/pacman.d/mirrorlist")
        })
        .expect("active mirrorlist must be copied to /mnt/etc/pacman.d/mirrorlist");

    assert!(mirror_idx < sync_idx, "mirrorlist must be verified before pacman -Sy");
    assert!(keyring_idx < sync_idx, "pacman-key must be checked before pacman -Sy");
    assert!(sync_idx < pacstrap_idx, "pacman -Sy must run before pacstrap");
    assert!(
        pacstrap_idx < target_mirror_idx,
        "/mnt/etc/pacman.d/mirrorlist must be copied after pacstrap"
    );
}

#[test]
fn pre_partition_teardown_network_dns_and_pacstrap_safeguards() {
    use furryties_setup::disk::build_pre_partition_cleanup_commands;
    use furryties_setup::install::{
        ensure_network_and_dns_cmd, ensure_pacman_keyring_cmd, ensure_pacstrap_installed_cmd,
    };

    // 1. Verify pre-partition cleanup runs before wipefs/sgdisk and partprobe+udevadm settle runs
    //    both after teardown and immediately after sgdisk before mkfs.fat (SATA and NVMe)
    for disk in ["/dev/sda", "/dev/nvme0n1"] {
        let cleanup = build_pre_partition_cleanup_commands(disk, "furryties_crypt");
        assert!(cleanup.iter().any(|c| c.contains("swapoff -a")));
        assert!(cleanup.iter().any(|c| c.contains("umount -R /mnt")));
        assert!(cleanup
            .iter()
            .any(|c| c.contains(&format!("lsblk -nr -o MOUNTPOINTS {disk}"))));
        assert!(cleanup
            .iter()
            .any(|c| c.contains("partprobe") && c.contains("udevadm settle")));

        let mut cfg = InstallConfig::default();
        cfg.target_disk = disk.into();
        let plan = build_full_installation_plan(&cfg);

        let umount_idx = plan
            .partition_commands
            .iter()
            .position(|c| c.contains("umount -R /mnt"))
            .expect("recursive /mnt unmount must run first");
        let wipefs_idx = plan
            .partition_commands
            .iter()
            .position(|c| c.contains("wipefs"))
            .expect("wipefs must exist");
        let sgdisk_root_idx = plan
            .partition_commands
            .iter()
            .position(|c| c.contains("FURRYTIES_ROOT") && c.contains("sgdisk"))
            .expect("sgdisk root partition step must exist");
        let post_sgdisk_settle_idx = plan
            .partition_commands
            .iter()
            .enumerate()
            .find(|(i, c)| *i > sgdisk_root_idx && c.contains("partprobe") && c.contains("udevadm settle"))
            .map(|(i, _)| i)
            .expect("partprobe + udevadm settle must run after sgdisk");
        let mkfs_fat_idx = plan
            .partition_commands
            .iter()
            .position(|c| c.contains("mkfs.fat"))
            .expect("mkfs.fat must exist");

        assert!(umount_idx < wipefs_idx, "cleanup must run before wipefs");
        assert!(
            post_sgdisk_settle_idx < mkfs_fat_idx,
            "partprobe + udevadm settle must run before mkfs.fat"
        );
    }

    // 2. Verify network/DNS gate, trustdb keyring check, and pacstrap arch-install-scripts self-check ordering
    let net_cmd = ensure_network_and_dns_cmd();
    assert!(net_cmd.contains("NetworkManager"));
    assert!(net_cmd.contains("getent hosts geo.mirror.pkgbuild.com"));
    assert!(net_cmd.contains("1.1.1.1") && net_cmd.contains("9.9.9.9"));

    let keyring_cmd = ensure_pacman_keyring_cmd();
    assert!(keyring_cmd.contains("/etc/pacman.d/gnupg/trustdb.gpg"));
    assert!(keyring_cmd.contains("pacman-key --init"));

    let pacstrap_guard = ensure_pacstrap_installed_cmd();
    assert!(pacstrap_guard.contains("command -v pacstrap"));
    assert!(pacstrap_guard.contains("arch-install-scripts"));

    let cfg = InstallConfig::default();
    let plan = build_full_installation_plan(&cfg);
    let exec = DryRunInstallExecutor::default();
    let logs = execute_installation_plan(&plan, &exec).expect("full safeguard dry-run");

    let net_idx = logs
        .iter()
        .position(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("getent hosts geo.mirror.pkgbuild.com"))
        .expect("network/DNS gate must run in Pacstrap phase");
    let sync_idx = logs
        .iter()
        .position(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("pacman -Sy --noconfirm"))
        .expect("pacman -Sy must run in Pacstrap phase");
    let pacstrap_check_idx = logs
        .iter()
        .position(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("arch-install-scripts"))
        .expect("arch-install-scripts check must run in Pacstrap phase");
    let pacstrap_run_idx = logs
        .iter()
        .position(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("pacstrap -K /mnt"))
        .expect("pacstrap -K /mnt must run in Pacstrap phase");

    assert!(net_idx < sync_idx, "network/DNS readiness gate must run before pacman -Sy");
    assert!(
        sync_idx < pacstrap_check_idx && pacstrap_check_idx < pacstrap_run_idx,
        "pacstrap availability check must run after pacman -Sy and before pacstrap -K /mnt"
    );
}

#[test]
fn firefox_steam_multilib_and_wayland_portal_packages_provisioned() {
    let required_pkgs = [
        "firefox",
        "steam",
        "mesa",
        "lib32-mesa",
        "vulkan-icd-loader",
        "lib32-vulkan-icd-loader",
        "xorg-xwayland",
        "xdg-desktop-portal",
        "xdg-desktop-portal-hyprland",
        "xdg-desktop-portal-gtk",
        "ttf-liberation",
        "noto-fonts",
        "hyprland",
        "dbus",
    ];

    // Bare-metal default plan
    let bare_cfg = InstallConfig::default();
    let bare_plan = build_full_installation_plan(&bare_cfg);
    for pkg in required_pkgs {
        assert!(
            bare_plan.packages.iter().any(|p| p == pkg),
            "default plan must include '{pkg}'"
        );
    }

    // VM plan (even with gaming toggled off, Firefox, Steam, and 32-bit Mesa/Vulkan remain installed)
    let mut vm_cfg = InstallConfig::for_host_environment(&[], true);
    vm_cfg.install_gaming = false;
    let vm_plan = build_full_installation_plan(&vm_cfg);
    for pkg in required_pkgs {
        assert!(
            vm_plan.packages.iter().any(|p| p == pkg),
            "VM plan must include '{pkg}'"
        );
    }
    assert!(vm_plan.chroot_script.contains("MOZ_ENABLE_WAYLAND=1"));
    assert!(vm_plan.chroot_script.contains("GDK_BACKEND=wayland,x11,*"));
    assert!(vm_plan.chroot_script.contains("/etc/skel/.config/hypr"));
    assert!(vm_plan.chroot_script.contains("/etc/skel/.config/matugen"));

    let exec = DryRunInstallExecutor::default();
    let logs = execute_installation_plan(&vm_plan, &exec).expect("dry-run vm plan");
    assert!(logs.iter().any(|l| l.phase == InstallPhase::Pacstrap && l.description.contains("[multilib]")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ProvisionFurryties && l.description.contains("/mnt/etc/skel/.config/hypr")));
    assert!(logs.iter().any(|l| l.phase == InstallPhase::ProvisionFurryties && l.description.contains("/mnt/etc/skel/.config/matugen")));
}

