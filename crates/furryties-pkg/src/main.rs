//! `furryties-pkg` CLI & GUI launcher for FurrytiesOS package management.

use anyhow::{Context, Result};
use clap::Parser;
use furryties_ipc::app_types::PackageQuery;
use furryties_pkg::alpm::{format_bytes, PackageDatabase};
use furryties_pkg::aur::audit_pkgbuild;
use furryties_pkg::cache::{plan_cache_cleanup, scan_cache_dir};
use furryties_pkg::mirrorlist::{default_furryties_mirrors, parse_mirrorlist, rank_mirrors, render_mirrorlist, MirrorFilter};
use furryties_pkg::snapshots::{generate_rollback_script, plan_pre_transaction_snapshot};
use furryties_pkg::transaction::PackageManager;
use furryties_pkg::PkgApp;
use furryties_ui::math::Vec2;
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "furryties-pkg",
    version,
    about = "FurrytiesOS native Arch ALPM + AUR package manager with PKGBUILD auditing & Btrfs snapshots"
)]
struct Cli {
    /// Search local and sync packages matching pattern
    #[arg(long)]
    query: Option<String>,

    /// List available upgrades comparing local vs sync DB
    #[arg(long)]
    updates: bool,

    /// List orphaned dependency packages
    #[arg(long)]
    orphans: bool,

    /// Static security audit of a local PKGBUILD file
    #[arg(long, value_name = "FILE")]
    audit_pkgbuild: Option<PathBuf>,

    /// Dry-run dependency & conflict plan for installing packages
    #[arg(long, num_args = 1..)]
    plan_install: Vec<String>,

    /// Dry-run reverse-dependency plan for removing packages
    #[arg(long, num_args = 1..)]
    plan_remove: Vec<String>,

    /// Cascade reverse dependents during --plan-remove
    #[arg(long)]
    cascade: bool,

    /// Include a pre-transaction Btrfs snapshot in planned commands
    #[arg(long)]
    snapshot: bool,

    /// Print a safe Btrfs rollback script for a given snapshot name
    #[arg(long, value_name = "SNAPSHOT")]
    rollback_script: Option<String>,

    /// Root Btrfs block device for --rollback-script
    #[arg(long, default_value = "/dev/mapper/furryties-root")]
    root_device: String,

    /// Rank and print optimal HTTPS mirrors (optional path to existing mirrorlist)
    #[arg(long)]
    rank_mirrors: Option<Option<PathBuf>>,

    /// Analyze a Pacman package cache directory for reclaimable space
    #[arg(long, value_name = "DIR")]
    analyze_cache: Option<PathBuf>,

    /// Number of recent versions to keep per installed package when analyzing cache
    #[arg(long, default_value_t = 2)]
    keep_versions: usize,

    /// Custom local ALPM database directory (defaults to /var/lib/pacman/local)
    #[arg(long)]
    local_db: Option<PathBuf>,

    /// Output results as JSON
    #[arg(long)]
    json: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let cli = Cli::parse();

    if let Some(pkgbuild_path) = &cli.audit_pkgbuild {
        let text = std::fs::read_to_string(pkgbuild_path)
            .with_context(|| format!("failed reading PKGBUILD {}", pkgbuild_path.display()))?;
        let report = audit_pkgbuild(&text);
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            println!(
                "PKGBUILD Audit: {} {}  |  Risk: {}/100  |  Auto-Build: {}",
                report.pkgname.as_deref().unwrap_or("unknown"),
                report.pkgver.as_deref().unwrap_or(""),
                report.risk_score,
                if report.safe_to_auto_build { "ALLOWED" } else { "BLOCKED" }
            );
            for f in &report.findings {
                println!(
                    "  [{}] L{} {} — {}",
                    f.severity.label(),
                    f.line,
                    f.rule_id,
                    f.rationale
                );
            }
        }
        return Ok(());
    }

    if let Some(snap_name) = &cli.rollback_script {
        println!("{}", generate_rollback_script(&cli.root_device, snap_name));
        return Ok(());
    }

    if let Some(maybe_path) = &cli.rank_mirrors {
        let mirrors = match maybe_path {
            Some(path) => {
                let raw = std::fs::read_to_string(path)
                    .with_context(|| format!("failed reading mirrorlist {}", path.display()))?;
                parse_mirrorlist(&raw)
            }
            None => default_furryties_mirrors(),
        };
        let ranked = rank_mirrors(&mirrors, &MirrorFilter::default());
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&ranked)?);
        } else {
            print!("{}", render_mirrorlist(&ranked, "Ranked by FurrytiesOS health score"));
        }
        return Ok(());
    }

    let mut mgr = match &cli.local_db {
        Some(dir) => PackageManager::new(PackageDatabase::load_local_dir(dir), "/.snapshots"),
        None => PackageManager::from_system_pacman(),
    };

    if let Some(cache_dir) = &cli.analyze_cache {
        let archives = scan_cache_dir(cache_dir);
        let installed: BTreeSet<String> = mgr.db.local.keys().cloned().collect();
        let plan = plan_cache_cleanup(&archives, &installed, cli.keep_versions, 0);
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        } else {
            println!(
                "Cache {}: {} archive(s) ({})  |  Reclaimable: {} archive(s) ({})",
                cache_dir.display(),
                plan.total_archives,
                format_bytes(plan.total_bytes),
                plan.remove_archives.len(),
                format_bytes(plan.reclaimable_bytes)
            );
        }
        return Ok(());
    }

    if !cli.plan_install.is_empty() {
        let planned = mgr
            .plan_transaction(&cli.plan_install, false, false, cli.snapshot)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&planned.summary)?);
        } else {
            println!("{}", planned.summary.message);
            println!("Install order: {}", planned.solved.install_order.join(" -> "));
            for cmd in &planned.shell_commands {
                println!("  $ {cmd}");
            }
        }
        return Ok(());
    }

    if !cli.plan_remove.is_empty() {
        let planned = mgr
            .plan_transaction(&cli.plan_remove, true, cli.cascade, cli.snapshot)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&planned.summary)?);
        } else {
            println!("{}", planned.summary.message);
            println!("Remove order: {}", planned.solved.remove_order.join(" -> "));
            for cmd in &planned.shell_commands {
                println!("  $ {cmd}");
            }
        }
        return Ok(());
    }

    if cli.snapshot {
        let (rec, cmds) = plan_pre_transaction_snapshot(
            &mgr.snapshots_root,
            "manual",
            &[],
            chrono::Utc::now(),
        );
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&rec)?);
        } else {
            println!("Planned snapshot: {}", rec.name);
            for c in cmds {
                println!("  $ {c}");
            }
        }
        return Ok(());
    }

    if cli.updates {
        let ups = mgr.updates();
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&ups)?);
        } else if ups.is_empty() {
            println!("System is up to date.");
        } else {
            for u in ups {
                println!(
                    "{:24} {} -> {} [{}]",
                    u.name, u.old_version, u.new_version, u.repo
                );
            }
        }
        return Ok(());
    }

    if cli.orphans {
        let orphans = mgr.orphans();
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&orphans)?);
        } else if orphans.is_empty() {
            println!("No orphaned packages.");
        } else {
            for o in orphans {
                println!(
                    "{:24} {:16} {}",
                    o.name,
                    o.version,
                    format_bytes(o.installed_size)
                );
            }
        }
        return Ok(());
    }

    if let Some(pattern) = cli.query {
        let q = PackageQuery {
            pattern,
            installed_only: false,
            updates_only: false,
            orphans_only: false,
            include_aur: true,
            limit: 50,
        };
        let recs = mgr.query(&q);
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&recs)?);
        } else {
            for r in recs {
                println!("{:24} {:18} — {}", r.name, r.version, r.description);
            }
        }
        return Ok(());
    }

    // Default interactive UI frame self-check / summary when invoked without subflags
    let app = PkgApp::new(mgr);
    let batch = app.render_frame(Vec2::new(1280.0, 800.0));
    println!(
        "furryties-pkg ready ({} installed, {} UI render commands)",
        app.manager.db.local.len(),
        batch.commands.len()
    );
    Ok(())
}
