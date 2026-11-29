//! `furryties-ctl` — FurrytiesOS command-line control utility binary.

use anyhow::Result;
use clap::Parser;
use furryties_ctl::cli::Cli;
use furryties_ctl::commands;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let out = commands::execute(cli).await?;
    print!("{out}");
    Ok(())
}
