//! `onyx-ctl` — Onyx OS command-line control utility binary.

use anyhow::Result;
use clap::Parser;
use onyx_ctl::cli::Cli;
use onyx_ctl::commands;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let out = commands::execute(cli).await?;
    print!("{out}");
    Ok(())
}
