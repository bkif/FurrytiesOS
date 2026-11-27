//! IPC bridge connecting `onyx-compositor` to `$XDG_RUNTIME_DIR/onyx.sock`
//! and `onyxd` for workspace snapshots, compositor commands, and live theme updates.

use crate::state::OnyxCompositorState;
use onyx_ipc::protocol::{Event, Request, Response, WireFormat};
use onyx_ipc::resolve_compositor_socket_path;
use onyx_ipc::server::IpcServer;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Runs the compositor's local IPC server.
pub async fn run_compositor_ipc(state: Arc<RwLock<OnyxCompositorState>>) -> anyhow::Result<()> {
    let sock = resolve_compositor_socket_path();
    let server = Arc::new(IpcServer::new(&sock, WireFormat::Json));
    let events_tx = server.event_sender();

    let handler_state = Arc::clone(&state);
    let handler = Arc::new(move |req: Request| {
        let st = Arc::clone(&handler_state);
        let ev_tx = events_tx.clone();
        async move {
            match req {
                Request::Ping => Response::Pong { uptime_secs: 0 },
                Request::Subscribe => Response::Subscribed,
                Request::GetWorkspaces => {
                    let snaps = st.read().await.workspace_snapshots();
                    Response::Workspaces(snaps)
                }
                Request::CompositorCommand(action) => {
                    let snaps = {
                        let mut guard = st.write().await;
                        guard.apply_action(action);
                        guard.workspace_snapshots()
                    };
                    let _ = ev_tx.send(Event::WorkspacesChanged(snaps));
                    Response::Ok
                }
                Request::ApplyTheme {
                    wallpaper,
                    seed_hex,
                    dark_mode,
                } => {
                    let res = if let Some(wp) = wallpaper {
                        onyx_theme::theme_from_wallpaper(&wp, dark_mode)
                    } else {
                        onyx_theme::theme_from_hex(
                            seed_hex.as_deref().unwrap_or("#6750A4"),
                            dark_mode,
                        )
                    };
                    match res {
                        Ok(tokens) => {
                            st.write().await.update_theme(tokens.clone());
                            let _ = ev_tx.send(Event::ThemeUpdated(Box::new(tokens.clone())));
                            Response::Theme(Box::new(tokens))
                        }
                        Err(e) => Response::Error(e.to_string()),
                    }
                }
                _ => Response::Error("unsupported compositor request".into()),
            }
        }
    });

    server.run(handler).await?;
    Ok(())
}
