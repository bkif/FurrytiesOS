//! `furryties-code` — FurrytiesOS native Liquid Glass code editor & IDE binary.

use anyhow::Result;
use clap::Parser;
use furryties_code::CodeApp;
use furryties_ipc::client::{ClientConfig, IpcClient};
use furryties_ipc::protocol::{Event, Request};
use furryties_ipc::resolve_daemon_socket_path;
use std::path::PathBuf;
use tracing::info;

#[derive(Debug, Parser)]
#[command(name = "furryties-code", version, about = "FurrytiesOS native Liquid Glass code editor")]
struct Cli {
    /// Workspace directory or file path to open.
    #[arg(default_value = ".")]
    target: PathBuf,

    /// Jump to 1-based line number when opening a file.
    #[arg(long)]
    line: Option<u32>,

    /// Jump to 1-based column number when opening a file.
    #[arg(long)]
    col: Option<u32>,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "furryties_code=info".into()),
        )
        .init();

    let cli = Cli::parse();
    let (root, initial_file) = if cli.target.is_file() {
        let parent = cli
            .target
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        (parent, Some(cli.target))
    } else {
        (cli.target, None)
    };

    let mut app = CodeApp::open(&root);
    if let Some(ref file) = initial_file {
        app.workspace.open_file(file, cli.line, cli.col)?;
    }

    let sock = resolve_daemon_socket_path();
    let client = IpcClient::connect(ClientConfig::new(&sock));
    let mut events = client.subscribe_events();

    let batch = app.render_frame(1440.0, 900.0, 40);
    info!(
        root = %root.display(),
        files = app.workspace.file_tree.all_files.len(),
        commands = batch.commands.len(),
        "furryties-code initialized"
    );

    if let Some(tab) = app.workspace.current_tab() {
        if let Some(ref path) = tab.buffer.path {
            let summary = app.workspace.lsp.diagnostics.to_ipc_summary(&root, path);
            let _ = client.request(Request::PublishCodeDiagnostics(summary)).await;
        }
    }

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            info!("furryties-code shutting down");
        }
        Ok(ev) = events.recv() => {
            if let Event::ThemeUpdated(t) = ev {
                app.theme = *t;
                let _ = app.render_frame(1440.0, 900.0, 40);
            }
        }
    }

    Ok(())
}
