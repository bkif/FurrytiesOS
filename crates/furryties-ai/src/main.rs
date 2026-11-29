//! `furryties-ai` CLI & Liquid Glass AI Assistant drawer launcher.

use anyhow::Result;
use clap::Parser;
use furryties_ai::ollama::OllamaClientConfig;
use furryties_ai::AiApp;
use furryties_ui::math::Vec2;
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "furryties-ai",
    version,
    about = "FurrytiesOS local Ollama AI assistant with BM25 workspace RAG & sandboxed OS tool calling"
)]
struct Cli {
    /// Local Ollama HTTP endpoint
    #[arg(long, default_value = "http://127.0.0.1:11434")]
    endpoint: String,

    /// Default Ollama model name
    #[arg(long, default_value = "qwen2.5-coder:7b")]
    model: String,

    /// Context window token budget
    #[arg(long, default_value_t = 8192)]
    token_budget: usize,

    /// Directory to index into local BM25 RAG context
    #[arg(long)]
    index_dir: Option<PathBuf>,

    /// Number of top RAG citations to attach to --ask
    #[arg(long, default_value_t = 4)]
    rag_top_k: usize,

    /// List locally installed Ollama models and exit
    #[arg(long)]
    list_models: bool,

    /// Search indexed workspace via BM25 RAG without calling Ollama
    #[arg(long)]
    rag_search: Option<String>,

    /// Send a single streaming prompt to Ollama and print deltas live
    #[arg(long)]
    ask: Option<String>,

    /// Emit JSON output where applicable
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
    let cfg = OllamaClientConfig::from_endpoint(&cli.endpoint)?;
    let mut app = AiApp::new(cfg, &cli.model, cli.token_budget);

    if let Some(dir) = &cli.index_dir {
        let count = app.index_workspace(dir);
        if !cli.json {
            eprintln!(
                "Indexed {count} file(s) ({} chunks) from {}",
                app.rag.chunks.len(),
                dir.display()
            );
        }
    }

    if let Some(rag_q) = &cli.rag_search {
        let hits = app.rag.query(rag_q, cli.rag_top_k);
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&hits)?);
        } else if hits.is_empty() {
            println!("No matching workspace snippets.");
        } else {
            for (i, h) in hits.iter().enumerate() {
                println!(
                    "[{}] {}:L{}-L{} (score={:.2})",
                    i + 1,
                    h.path.display(),
                    h.start_line,
                    h.end_line,
                    h.score
                );
            }
        }
        return Ok(());
    }

    if cli.list_models {
        let ok = app.refresh_models().await;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&app.ui.available_models)?);
        } else if !ok {
            println!("Ollama offline at {}", cli.endpoint);
        } else if app.ui.available_models.is_empty() {
            println!("No models installed in Ollama.");
        } else {
            for m in &app.ui.available_models {
                println!(
                    "{:28} {:8} {:10} {:.1} GiB",
                    m.name,
                    m.parameter_size,
                    m.quantization,
                    m.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
                );
            }
        }
        return Ok(());
    }

    if let Some(prompt) = &cli.ask {
        let res = app
            .ask_streaming(prompt, cli.rag_top_k, |chunk| {
                if !cli.json && !chunk.delta.is_empty() {
                    print!("{}", chunk.delta);
                    let _ = std::io::stdout().flush();
                }
            })
            .await?;

        if cli.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "reply": res.reply_text,
                    "chunks": res.chunks_received,
                    "tokens_per_sec": res.tokens_per_sec,
                    "pending_confirmations": res.pending_confirmations,
                    "immediate_requests": res.immediate_ipc_requests.len(),
                }))?
            );
        } else {
            println!();
            if let Some(tps) = res.tokens_per_sec {
                eprintln!("[{tps:.1} tok/s, {} chunk(s)]", res.chunks_received);
            }
            if res.pending_confirmations > 0 {
                eprintln!(
                    "{} tool action(s) queued for explicit user confirmation.",
                    res.pending_confirmations
                );
            }
        }
        return Ok(());
    }

    let batch = app.render_frame(Vec2::new(520.0, 820.0));
    println!(
        "furryties-ai ready [endpoint={}, model={}, {} UI commands]",
        app.client.config.base_url(),
        app.ui.active_model,
        batch.commands.len()
    );
    Ok(())
}
