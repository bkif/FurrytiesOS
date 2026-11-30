//! `furryties-setup` — FurrytiesOS interactive TUI & scriptable installer binary.

use anyhow::Result;
use clap::Parser;
use furryties_setup::disk::discover_disks;
use furryties_setup::install::{
    build_full_installation_plan, execute_installation_plan, DryRunInstallExecutor, InstallConfig,
    SystemInstallExecutor,
};
use furryties_setup::tui;
use furryties_setup::validate::validate_install_config;
use std::path::PathBuf;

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

    /// Target block device override (e.g. /dev/nvme0n1).
    #[arg(long)]
    disk: Option<String>,

    /// Validate configuration and exit with non-zero status on errors.
    #[arg(long)]
    validate_only: bool,

    /// Run the TUI wizard in dry-run mode (do not modify disks).
    #[arg(long, default_value_t = true)]
    dry_run: bool,

    /// Perform a live installation (disables `--dry-run`).
    #[arg(long)]
    execute: bool,

    /// Execute the generated installation plan headlessly (honors `--execute` vs dry-run).
    #[arg(long)]
    apply_plan: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mut cfg = InstallConfig::default();
    if let Some(d) = args.disk {
        cfg.target_disk = d;
    }
    cfg.enable_luks2 = args.luks2;

    if args.validate_only {
        let disks = discover_disks();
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
        let disks = discover_disks();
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

    tui::run_wizard(dry_run)
}
