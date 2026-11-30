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
    resolve_partition_paths, StorageTransport, SwapMode,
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

    let fstab_ssd = generate_fstab("LABEL=FURRYTIES_ROOT", "LABEL=FURRYTIES_EFI", &BtrfsLayout::default(), true, false);
    assert!(fstab_ssd.contains("discard=async"));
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
}
