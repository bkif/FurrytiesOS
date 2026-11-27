//! `onyx-setup` — Onyx OS interactive TUI installer (`ratatui` + `crossterm`).

mod disk;
mod install;
mod tui;

use anyhow::Result;
use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "onyx-setup", version, about = "Onyx OS TUI Installer")]
struct Args {
    /// Print the generated partition and package plan without launching the TUI.
    #[arg(long)]
    print_plan: bool,

    /// Run the TUI wizard in dry-run mode (do not modify disks).
    #[arg(long, default_value_t = true)]
    dry_run: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.print_plan {
        let cfg = install::InstallConfig::default();
        println!("=== Onyx OS Partition Plan ({}) ===", cfg.target_disk);
        for cmd in disk::build_partition_plan(&cfg.target_disk) {
            println!("  {cmd}");
        }
        println!("\n=== Selected Packages ===");
        println!("  {}", install::resolve_packages(&cfg).join(" "));
        return Ok(());
    }
    tui::run_wizard(args.dry_run)
}
