//! Persistent JSON conversation store, local Ollama model preset selector,
//! token-budget sliding context window, and allowlisted desktop-action
//! confirmation queue for `furryties-ai`.

use chrono::{DateTime, Utc};
use furryties_ipc::app_types::AiRole;
use furryties_ipc::protocol::Request;
use furryties_ipc::types::{NotificationPayload, NotificationUrgency, PerformanceProfile};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Curated local Ollama model profile offered in the `furryties-ai` drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPreset {
    pub id: String,
    pub label: String,
    pub parameter_size: String,
    pub recommended_ctx_tokens: usize,
    pub specialization: String,
}

/// Returns the default FurrytiesOS local-first model catalog.
pub fn default_model_presets() -> Vec<ModelPreset> {
    vec![
        ModelPreset {
            id: "qwen2.5-coder:14b".into(),
            label: "Qwen 2.5 Coder 14B".into(),
            parameter_size: "14B Q4_K_M".into(),
            recommended_ctx_tokens: 16_384,
            specialization: "Rust, C/C++, Wayland & systems debugging".into(),
        },
        ModelPreset {
            id: "gemma4:12b".into(),
            label: "Gemma 4 12B".into(),
            parameter_size: "12B Q4_K_M".into(),
            recommended_ctx_tokens: 12_288,
            specialization: "General desktop reasoning & Arch administration".into(),
        },
        ModelPreset {
            id: "llama3.1:8b".into(),
            label: "Llama 3.1 8B".into(),
            parameter_size: "8B Q4_K_M".into(),
            recommended_ctx_tokens: 8_192,
            specialization: "Fast low-VRAM chat & quick shell explanations".into(),
        },
    ]
}

/// One persisted turn inside a [`ConversationThread`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: Uuid,
    pub role: AiRole,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub estimated_tokens: usize,
    pub citations: Vec<String>,
}

impl StoredMessage {
    pub fn new(role: AiRole, content: impl Into<String>, citations: Vec<String>) -> Self {
        let text = content.into();
        let estimated_tokens = estimate_tokens(&text);
        Self {
            id: Uuid::new_v4(),
            role,
            content: text,
            created_at: Utc::now(),
            estimated_tokens,
            citations,
        }
    }
}

/// Complete persisted AI conversation thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationThread {
    pub id: Uuid,
    pub title: String,
    pub model: String,
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub messages: Vec<StoredMessage>,
}

impl ConversationThread {
    pub fn new(title: impl Into<String>, model: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            model: model.into(),
            pinned: false,
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
        }
    }

    pub fn push_message(
        &mut self,
        role: AiRole,
        content: impl Into<String>,
        citations: Vec<String>,
    ) {
        let msg = StoredMessage::new(role, content, citations);
        if self.title == "New Chat" && role == AiRole::User {
            self.title = derive_thread_title(&msg.content);
        }
        self.messages.push(msg);
        self.updated_at = Utc::now();
    }

    /// Selects the newest suffix of messages fitting within `max_tokens` (preserving
    /// chronological order) so long conversations never overflow Ollama's context window.
    pub fn window_messages(&self, max_tokens: usize) -> Vec<&StoredMessage> {
        let mut used = 0usize;
        let mut selected_rev = Vec::new();
        for msg in self.messages.iter().rev() {
            let cost = msg.estimated_tokens.max(1);
            if used + cost > max_tokens && !selected_rev.is_empty() {
                break;
            }
            used += cost;
            selected_rev.push(msg);
        }
        selected_rev.reverse();
        selected_rev
    }

    pub fn total_estimated_tokens(&self) -> usize {
        self.messages.iter().map(|m| m.estimated_tokens).sum()
    }
}

/// Filesystem-backed JSON store for `furryties-ai` conversation threads.
#[derive(Debug, Clone)]
pub struct ConversationStore {
    root_dir: PathBuf,
}

impl ConversationStore {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn thread_path(&self, id: Uuid) -> PathBuf {
        self.root_dir.join(format!("{id}.json"))
    }

    /// Atomically writes `thread` to `<root_dir>/<uuid>.json` via write-temp-then-rename.
    pub fn save(&self, thread: &ConversationThread) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.root_dir)?;
        let dest = self.thread_path(thread.id);
        let tmp = self.root_dir.join(format!(".{}.json.tmp", thread.id));
        let json = serde_json::to_string_pretty(thread)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &dest)?;
        Ok(dest)
    }

    /// Loads one thread by UUID.
    pub fn load(&self, id: Uuid) -> std::io::Result<ConversationThread> {
        let raw = std::fs::read_to_string(self.thread_path(id))?;
        serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    /// Deletes a persisted thread file if it exists.
    pub fn delete(&self, id: Uuid) -> std::io::Result<()> {
        let path = self.thread_path(id);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// Lists all persisted threads sorted by pinned first, then newest `updated_at` descending.
    pub fn list_threads(&self) -> std::io::Result<Vec<ConversationThread>> {
        if !self.root_dir.exists() {
            return Ok(Vec::new());
        }
        let mut threads = Vec::new();
        for entry in std::fs::read_dir(&self.root_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(thread) = serde_json::from_str::<ConversationThread>(&raw) {
                    threads.push(thread);
                }
            }
        }
        threads.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        Ok(threads)
    }

    /// Searches thread titles and message contents case-insensitively.
    pub fn search_threads(&self, query: &str) -> std::io::Result<Vec<ConversationThread>> {
        let needle = query.trim().to_ascii_lowercase();
        let all = self.list_threads()?;
        if needle.is_empty() {
            return Ok(all);
        }
        Ok(all
            .into_iter()
            .filter(|t| {
                t.title.to_ascii_lowercase().contains(&needle)
                    || t.messages
                        .iter()
                        .any(|m| m.content.to_ascii_lowercase().contains(&needle))
            })
            .collect())
    }
}

/// Strictly allowlisted desktop actions that the AI assistant may propose for user confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AllowlistedDesktopAction {
    ApplyTheme {
        wallpaper: Option<PathBuf>,
        seed_hex: Option<String>,
        dark_mode: bool,
    },
    SetWallpaper {
        path: PathBuf,
    },
    SetProfile {
        profile: PerformanceProfile,
    },
    PushNotification {
        title: String,
        body: String,
        urgency: NotificationUrgency,
    },
}

impl AllowlistedDesktopAction {
    /// Human-readable confirmation summary shown in the approval card.
    pub fn summary(&self) -> String {
        match self {
            Self::ApplyTheme {
                seed_hex,
                dark_mode,
                ..
            } => format!(
                "Apply {} Matugen theme (seed: {})",
                if *dark_mode { "dark" } else { "light" },
                seed_hex.as_deref().unwrap_or("wallpaper-derived")
            ),
            Self::SetWallpaper { path } => format!("Switch wallpaper to {}", path.display()),
            Self::SetProfile { profile } => format!("Switch performance profile to {profile}"),
            Self::PushNotification { title, .. } => format!("Send desktop notification '{title}'"),
        }
    }

    /// Converts an approved allowlisted action into a concrete `furryties-ipc` [`Request`].
    pub fn to_ipc_request(&self) -> Request {
        match self {
            Self::ApplyTheme {
                wallpaper,
                seed_hex,
                dark_mode,
            } => Request::ApplyTheme {
                wallpaper: wallpaper.clone(),
                seed_hex: seed_hex.clone(),
                dark_mode: *dark_mode,
            },
            Self::SetWallpaper { path } => Request::SetWallpaper(path.clone()),
            Self::SetProfile { profile } => Request::SetProfile(*profile),
            Self::PushNotification {
                title,
                body,
                urgency,
            } => {
                let mut payload = NotificationPayload::new("furryties-ai", title.clone(), body.clone());
                payload.urgency = *urgency;
                Request::PushNotification(payload)
            }
        }
    }
}

/// Review decision state for a queued AI desktop action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionApprovalState {
    Pending,
    Approved,
    Denied,
}

/// Queued desktop action awaiting explicit human approval before IPC dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedDesktopAction {
    pub id: Uuid,
    pub rationale: String,
    pub action: AllowlistedDesktopAction,
    pub state: ActionApprovalState,
    pub created_at: DateTime<Utc>,
}

/// Confirmation queue guarding every AI-proposed OS mutation.
#[derive(Debug, Clone, Default)]
pub struct PendingActionQueue {
    items: Vec<QueuedDesktopAction>,
}

impl PendingActionQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(
        &mut self,
        rationale: impl Into<String>,
        action: AllowlistedDesktopAction,
    ) -> Uuid {
        let id = Uuid::new_v4();
        self.items.push(QueuedDesktopAction {
            id,
            rationale: rationale.into(),
            action,
            state: ActionApprovalState::Pending,
            created_at: Utc::now(),
        });
        id
    }

    /// Approves `id` and returns the ready-to-send `furryties-ipc` [`Request`].
    pub fn approve(&mut self, id: Uuid) -> Option<Request> {
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id && i.state == ActionApprovalState::Pending)?;
        item.state = ActionApprovalState::Approved;
        Some(item.action.to_ipc_request())
    }

    /// Denies `id` without dispatching any IPC mutation.
    pub fn deny(&mut self, id: Uuid) -> bool {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|i| i.id == id && i.state == ActionApprovalState::Pending)
        {
            item.state = ActionApprovalState::Denied;
            true
        } else {
            false
        }
    }

    pub fn pending(&self) -> Vec<&QueuedDesktopAction> {
        self.items
            .iter()
            .filter(|i| i.state == ActionApprovalState::Pending)
            .collect()
    }

    pub fn all(&self) -> &[QueuedDesktopAction] {
        &self.items
    }
}

pub fn estimate_tokens(text: &str) -> usize {
    (text.len() / 4).max(1)
}

fn derive_thread_title(prompt: &str) -> String {
    let clean: String = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut title: String = clean.chars().take(48).collect();
    if clean.chars().count() > 48 {
        title.push('…');
    }
    if title.is_empty() {
        "New Chat".into()
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_store_roundtrip_and_token_window() {
        let dir = std::env::temp_dir().join(format!("furryties_ai_store_{}", Uuid::new_v4()));
        let store = ConversationStore::new(&dir);

        let mut thread = ConversationThread::new("New Chat", "qwen2.5-coder:14b");
        thread.push_message(
            AiRole::User,
            "Explain DRM dirty-rect flushing on vmwgfx in FurrytiesOS",
            vec![],
        );
        thread.push_message(
            AiRole::Assistant,
            "On vmwgfx legacy KMS, call drmModeDirtyFB after copying pitch-aligned XRGB8888 scanlines.",
            vec!["crates/furryties-compositor/src/drm_blitter.rs:1-40".into()],
        );
        thread.push_message(AiRole::User, "Show short summary", vec![]);

        assert!(thread.title.starts_with("Explain DRM dirty-rect"));
        store.save(&thread).expect("save thread");

        let loaded = store.load(thread.id).expect("load thread");
        assert_eq!(loaded.messages.len(), 3);

        let found = store.search_threads("vmwgfx").expect("search threads");
        assert_eq!(found.len(), 1);

        let window = loaded.window_messages(10);
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].content, "Show short summary");

        store.delete(thread.id).expect("delete thread");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn allowlisted_action_queue_approves_and_denies() {
        let mut queue = PendingActionQueue::new();
        let id1 = queue.enqueue(
            "User requested high-FPS gaming tuning",
            AllowlistedDesktopAction::SetProfile {
                profile: PerformanceProfile::Gaming,
            },
        );
        let id2 = queue.enqueue(
            "Switch to dark theme",
            AllowlistedDesktopAction::ApplyTheme {
                wallpaper: None,
                seed_hex: Some("#89B4FA".into()),
                dark_mode: true,
            },
        );

        assert_eq!(queue.pending().len(), 2);
        let req = queue.approve(id1).expect("should produce IPC Request");
        assert_eq!(req, Request::SetProfile(PerformanceProfile::Gaming));
        assert!(queue.approve(id1).is_none());
        assert!(queue.deny(id2));
        assert_eq!(queue.pending().len(), 0);
    }
}
