//! `furryties-setup` — FurrytiesOS interactive TUI & scriptable installer binary.

use anyhow::Result;
use clap::Parser;
use furryties_setup::disk::discover_disks;
use furryties_setup::install::{
    build_full_installation_plan, execute_installation_plan, DryRunInstallExecutor, InstallConfig,
    SystemInstallExecutor,
};
use furryties_setup::tui::{self, WizardOutcome};
use furryties_setup::validate::validate_install_config;
use std::path::PathBuf;

/// Exit status returned to `.bash_profile` when the user chooses
/// `[Boot Live Desktop Without Installing]` inside the Live ISO setup wizard.
const EXIT_CODE_BOOT_LIVE_DESKTOP: i32 = 10;

#[derive(Debug, Parser)]
#[command(name = "furryties-setup", version, about = "FurrytiesOS UEFI/Btrfs/LUKS2 Installer")]
struct Args {
    /// Print the generated partition, bootloader, and package plan without launching the TUI.
    #[arg(long)]
    print_plan: bool,

    /// Export the complete installation blueprint as JSON to a file path.
    #[arg(long)]
    export_plan: Option<PathBuf>,

    /// Enable LUKS2 encryption in `--print-plan` / `--export-plan` mode.
    #[arg(long)]
    luks2: bool,

    /// Target block device override (e.g. /dev/sda or /dev/nvme0n1).
    #[arg(long)]
    disk: Option<String>,

    /// Validate configuration and exit with non-zero status on errors.
    #[arg(long)]
    validate_only: bool,

    /// Run the installer in non-destructive dry-run simulation mode (do not modify disks).
    #[arg(long, default_value_t = false)]
    dry_run: bool,

    /// Explicitly force live disk installation (overrides `--dry-run`).
    #[arg(long)]
    execute: bool,

    /// Indicate the wizard was launched automatically from the Live ISO boot sequence.
    #[arg(long, default_value_t = false)]
    live_iso: bool,

    /// Execute the generated installation plan headlessly (honors `--dry-run` vs `--execute`).
    #[arg(long)]
    apply_plan: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let disks = discover_disks();
    let mut cfg = InstallConfig::for_detected_host(&disks);
    if let Some(d) = args.disk {
        cfg.target_disk = d;
    }
    cfg.enable_luks2 = args.luks2;

    if args.validate_only {
        let report = validate_install_config(&cfg, &disks);
        println!("{}", serde_json::to_string_pretty(&report)?);
        if !report.is_valid() {
            anyhow::bail!("validation failed with {} error(s)", report.errors.len());
        }
        return Ok(());
    }

    if let Some(path) = args.export_plan {
        let plan = build_full_installation_plan(&cfg);
        std::fs::write(&path, serde_json::to_string_pretty(&plan)?)?;
        println!("Exported installation plan to {}", path.display());
        return Ok(());
    }

    if args.print_plan {
        let plan = build_full_installation_plan(&cfg);
        println!("=== FurrytiesOS Partition Plan ({}) ===", plan.config.target_disk);
        for cmd in &plan.partition_commands {
            println!("  {cmd}");
        }
        println!("\n=== Selected Packages ({}) ===", plan.packages.len());
        println!("  {}", plan.packages.join(" "));
        println!("\n=== Primary Boot Entry ===");
        println!("{}", plan.primary_boot_entry);
        return Ok(());
    }

    let dry_run = args.dry_run && !args.execute;

    if args.apply_plan {
        let report = validate_install_config(&cfg, &disks);
        if !dry_run && !report.is_valid() {
            anyhow::bail!(
                "refusing live install due to {} validation error(s): {}",
                report.errors.len(),
                report.errors.join("; ")
            );
        }
        let plan = build_full_installation_plan(&cfg);
        let logs = if dry_run {
            let exec = DryRunInstallExecutor::default();
            execute_installation_plan(&plan, &exec)?
        } else {
            let exec = SystemInstallExecutor;
            execute_installation_plan(&plan, &exec)?
        };
        for entry in &logs {
            let tag = if entry.dry_run { "[DRY-RUN]" } else { "[OK]" };
            println!("{tag} {:?}: {}", entry.phase, entry.description);
        }
        return Ok(());
    }

    match tui::run_wizard_with_options(dry_run, args.live_iso)? {
        WizardOutcome::BootLiveDesktop => std::process::exit(EXIT_CODE_BOOT_LIVE_DESKTOP),
        WizardOutcome::Installed | WizardOutcome::Cancelled => Ok(()),
    }
}
