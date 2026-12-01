//! IPC bridge connecting `furryties-compositor` to `$XDG_RUNTIME_DIR/furryties-compositor.sock`
//! and `furrytiesd` for workspace snapshots, output topology, live glass/keymap tuning,
//! compositor commands, and Matugen theme broadcasts.

use crate::state::FurrytiesCompositorState;
use furryties_ipc::peer::AccessPolicy;
use furryties_ipc::protocol::{Event, Request, Response, WireFormat};
use furryties_ipc::resolve_compositor_socket_path;
use furryties_ipc::server::{IpcServer, ServerConfig};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

/// Dispatches a single IPC [`Request`] against `state` and returns `(Response, Option<Event>)`.
pub async fn dispatch_compositor_request(
    state: &Arc<RwLock<FurrytiesCompositorState>>,
    started_at: Instant,
    req: Request,
) -> (Response, Option<Event>) {
    match req {
        Request::Ping => (
            Response::Pong {
                uptime_secs: started_at.elapsed().as_secs(),
            },
            None,
        ),
        Request::Heartbeat {
            client_timestamp_ms,
        } => (
            Response::HeartbeatAck {
                client_timestamp_ms,
                server_timestamp_ms: started_at.elapsed().as_millis() as u64,
            },
            None,
        ),
        Request::Subscribe => (Response::Subscribed, None),
        Request::SubscribeTopics(topics) => (Response::SubscribedTopics(topics), None),
        Request::UnsubscribeTopics(_) => (Response::Ok, None),
        Request::GetWorkspaces => {
            let snaps = state.read().await.workspace_snapshots();
            (Response::Workspaces(snaps), None)
        }
        Request::GetOutputs => {
            let outs = state.read().await.output_snapshots();
            (Response::Outputs(outs), None)
        }
        Request::CompositorCommand(action) => {
            let snaps = {
                let mut guard = state.write().await;
                guard.apply_action(action);
                guard.workspace_snapshots()
            };
            (Response::Ok, Some(Event::WorkspacesChanged(snaps)))
        }
        Request::SetGlassParams(patch) => {
            let tokens = {
                let mut guard = state.write().await;
                guard.apply_glass_params(&patch);
                guard.theme.clone()
            };
            (
                Response::Theme(Box::new(tokens.clone())),
                Some(Event::ThemeUpdated(Box::new(tokens))),
            )
        }
        Request::SetKeymap(spec) => {
            state.write().await.apply_keymap(&spec);
            (Response::Ok, None)
        }
        Request::SetWallpaper(path) => {
            let dark_mode = {
                let mut guard = state.write().await;
                guard.set_wallpaper(&path);
                guard.theme.dark_mode
            };
            let theme_path = path.clone();
            if let Ok(Ok(tokens)) = tokio::task::spawn_blocking(move || {
                furryties_theme::theme_from_wallpaper_with_preset(&theme_path, dark_mode)
            })
            .await
            {
                state.write().await.update_theme(tokens);
            }
            (Response::Ok, Some(Event::WallpaperChanged(path)))
        }
        Request::ApplyTheme {
            wallpaper,
            seed_hex,
            dark_mode,
        } => {
            let res = if let Some(ref hex) = seed_hex {
                furryties_theme::theme_from_hex(hex, dark_mode).map(|mut tokens| {
                    tokens.wallpaper = wallpaper;
                    tokens
                })
            } else if let Some(wp) = wallpaper {
                match tokio::task::spawn_blocking(move || {
                    furryties_theme::theme_from_wallpaper_with_preset(&wp, dark_mode)
                })
                .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        return (
                            Response::Error(format!("theme extraction task failed: {e}")),
                            None,
                        );
                    }
                }
            } else {
                furryties_theme::theme_from_hex("#6750A4", dark_mode)
            };
            match res {
                Ok(tokens) => {
                    state.write().await.update_theme(tokens.clone());
                    (
                        Response::Theme(Box::new(tokens.clone())),
                        Some(Event::ThemeUpdated(Box::new(tokens))),
                    )
                }
                Err(e) => (Response::Error(e.to_string()), None),
            }
        }
        _ => (Response::Error("unsupported compositor request".into()), None),
    }
}

/// Runs the compositor's local Unix socket IPC server.
pub async fn run_compositor_ipc(state: Arc<RwLock<FurrytiesCompositorState>>) -> anyhow::Result<()> {
    let sock = resolve_compositor_socket_path();
    let mut cfg = ServerConfig::new(&sock, WireFormat::Json);
    cfg.access_policy = AccessPolicy::system_daemon();
    cfg.socket_mode = Some(0o660);
    let server = Arc::new(IpcServer::with_config(cfg));
    let events_tx = server.event_sender();
    let started_at = Instant::now();

    let handler_state = Arc::clone(&state);
    let handler = Arc::new(move |req: Request| {
        let st = Arc::clone(&handler_state);
        let ev_tx = events_tx.clone();
        async move {
            let (resp, maybe_ev) = dispatch_compositor_request(&st, started_at, req).await;
            if let Some(ev) = maybe_ev {
                let _ = ev_tx.send(ev);
            }
            resp
        }
    });

    server.run(handler).await?;
    Ok(())
}
