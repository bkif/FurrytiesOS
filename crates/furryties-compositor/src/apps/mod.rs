//! Built-in interactive compositor application surfaces rendered directly onto
//! the DRM/KMS `Xrgb8888Canvas` framebuffer with real keyboard and mouse input.
//!
//! Provides built-in interactive desktop applications rendered directly onto the compositor canvas:
//! - [`terminal::TerminalApp`] (`furryties-term`): real Linux PTY `/bin/bash -l` shell
//! - [`files::FilesApp`] (`furryties-files`): interactive filesystem explorer
//! - [`monitor::MonitorApp`] (`furryties-monitor`): live `/proc` CPU/RAM/process monitor
//! - [`settings::SettingsApp`] (`furryties-settings`): wallpaper switcher & Matugen presets
//! - [`editor::EditorApp`] (`furryties-code`): interactive multi-line text/code editor
//! - [`launcher::LauncherApp`] (`furryties-launcher`): searchable app & command launcher
//! - [`power::PowerMenuApp`] (`furryties-power`): Reboot / Shutdown / TTY2 / Cancel menu

pub mod editor;
pub mod files;
pub mod launcher;
pub mod monitor;
pub mod power;
pub mod settings;
pub mod terminal;

use crate::drm_blitter::Xrgb8888Canvas;
use crate::input::keybinds::Modifiers;
use furryties_ui::math::Rect;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Visual theme context passed to every [`InteractiveApp::render`] call.
#[derive(Debug, Clone)]
pub struct AppTheme {
    pub accent_rgb: [u8; 3],
    pub dark_mode: bool,
    pub glass_tint: [f32; 4],
    pub glass_rim: [f32; 4],
    pub active_wallpaper: String,
    pub seed_hex: String,
    pub xkb_label: String,
}

impl Default for AppTheme {
    fn default() -> Self {
        Self {
            accent_rgb: [232, 162, 184],
            dark_mode: true,
            glass_tint: [0.07, 0.08, 0.12, 0.84],
            glass_rim: [1.0, 1.0, 1.0, 0.22],
            active_wallpaper: furryties_theme::DEFAULT_WALLPAPER_PATH.to_string(),
            seed_hex: furryties_theme::LULU_PASTEL_SEED_HEX.to_string(),
            xkb_label: "CH-FR".to_string(),
        }
    }
}

/// Action returned by an interactive app to request compositor-level operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppCommand {
    None,
    /// Open or focus a built-in or external app by `app_id`.
    LaunchApp(String),
    /// Open a filesystem path inside the built-in Code Editor (`furryties-code`).
    OpenFileInEditor(PathBuf),
    /// Switch the live/static desktop wallpaper immediately.
    SetWallpaper(PathBuf),
    /// Apply a Matugen HCT color seed + dark/light preset immediately.
    ApplyThemePreset { seed_hex: String, dark_mode: bool },
    /// Spawn or focus a terminal and execute the provided shell command.
    RunInTerminal(String),
    /// Close the emitting window or dismiss the emitting overlay.
    CloseSelf,
    /// Show a transient status toast below the TopBar.
    Toast(String),
    /// Execute `systemctl reboot`.
    PowerReboot,
    /// Execute `systemctl poweroff`.
    PowerShutdown,
    /// Switch virtual terminal to `tty2` (`chvt 2`).
    PowerSwitchTty2,
    /// Lock the active compositor session.
    PowerLockSession,
}

/// Trait implemented by every interactive built-in compositor application surface.
pub trait InteractiveApp: Send {
    /// Canonical application identifier (e.g. `"furryties-term"`).
    fn app_id(&self) -> &str;

    /// Dynamic window title shown in the window header bar and TopBar.
    fn title(&self) -> String;

    /// Renders the interactive application UI inside `rect` on `canvas`.
    fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme);

    /// Handles a keyboard key-down or repeat event routed from the compositor.
    fn handle_key(&mut self, key: u16, mods: Modifiers, ch: Option<char>) -> AppCommand;

    /// Handles a left mouse click at screen coordinates `(x, y)` inside `rect`.
    fn handle_click(&mut self, x: f32, y: f32, rect: Rect) -> AppCommand;

    /// Non-blocking periodic tick (drains PTY output, refreshes `/proc`, etc.).
    /// Returns `true` when visual contents changed and a redraw should be scheduled.
    fn tick(&mut self) -> bool {
        false
    }

    /// Optional hook to load a file into an editor or navigate a file manager.
    fn open_path(&mut self, _path: &Path) -> bool {
        false
    }

    /// Optional hook to submit a command string into a terminal instance.
    fn send_command(&mut self, _cmd: &str) -> bool {
        false
    }

    /// Cleanly shuts down background threads and child processes before window removal.
    fn shutdown(&mut self) {}
}

/// Thread-safe, `Clone + Debug + Send + Sync` handle wrapping a concrete [`InteractiveApp`].
#[derive(Clone)]
pub struct AppHandle {
    inner: Arc<Mutex<Box<dyn InteractiveApp>>>,
    cached_app_id: String,
}

impl std::fmt::Debug for AppHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppHandle")
            .field("app_id", &self.cached_app_id)
            .finish()
    }
}

impl AppHandle {
    pub fn new<A: InteractiveApp + 'static>(app: A) -> Self {
        let cached_app_id = app.app_id().to_string();
        Self {
            inner: Arc::new(Mutex::new(Box::new(app))),
            cached_app_id,
        }
    }

    pub fn app_id(&self) -> &str {
        &self.cached_app_id
    }

    pub fn title(&self) -> String {
        self.inner
            .lock()
            .map(|a| a.title())
            .unwrap_or_else(|_| self.cached_app_id.clone())
    }

    pub fn render(&self, canvas: &mut Xrgb8888Canvas<'_>, rect: Rect, theme: &AppTheme) {
        if let Ok(app) = self.inner.lock() {
            app.render(canvas, rect, theme);
        }
    }

    pub fn handle_key(&self, key: u16, mods: Modifiers, ch: Option<char>) -> AppCommand {
        self.inner
            .lock()
            .map(|mut a| a.handle_key(key, mods, ch))
            .unwrap_or(AppCommand::None)
    }

    pub fn handle_click(&self, x: f32, y: f32, rect: Rect) -> AppCommand {
        self.inner
            .lock()
            .map(|mut a| a.handle_click(x, y, rect))
            .unwrap_or(AppCommand::None)
    }

    pub fn tick(&self) -> bool {
        self.inner.lock().map(|mut a| a.tick()).unwrap_or(false)
    }

    pub fn open_path(&self, path: &Path) -> bool {
        self.inner
            .lock()
            .map(|mut a| a.open_path(path))
            .unwrap_or(false)
    }

    pub fn send_command(&self, cmd: &str) -> bool {
        self.inner
            .lock()
            .map(|mut a| a.send_command(cmd))
            .unwrap_or(false)
    }

    pub fn shutdown(&self) {
        if let Ok(mut a) = self.inner.lock() {
            a.shutdown();
        }
    }
}

/// Returns `true` if `app_id` is handled natively by a built-in interactive compositor app
/// (so the compositor does not need to spawn a redundant headless CLI binary).
pub fn is_builtin_interactive_app(app_id: &str) -> bool {
    matches!(
        app_id,
        "furryties-term"
            | "furryties-files"
            | "furryties-monitor"
            | "furryties-settings"
            | "furryties-code"
            | "furryties-launcher"
            | "furryties-power"
            | "furryties-ai"
    )
}

/// Instantiates the interactive application surface for `app_id`, if supported natively.
pub fn create_interactive_app(app_id: &str) -> Option<AppHandle> {
    match app_id {
        "furryties-term" => Some(AppHandle::new(terminal::TerminalApp::new())),
        "furryties-files" => Some(AppHandle::new(files::FilesApp::new())),
        "furryties-monitor" => Some(AppHandle::new(monitor::MonitorApp::new())),
        "furryties-settings" => Some(AppHandle::new(settings::SettingsApp::new())),
        "furryties-code" => Some(AppHandle::new(editor::EditorApp::new())),
        "furryties-launcher" => Some(AppHandle::new(launcher::LauncherApp::new())),
        "furryties-power" => Some(AppHandle::new(power::PowerMenuApp::new())),
        "furryties-ai" => {
            let mut term = terminal::TerminalApp::new_with_app_id(
                "furryties-ai",
                "Furryties AI Terminal",
            );
            term.send_command("echo 'Furryties AI Studio Ready (ollama list)'");
            Some(AppHandle::new(term))
        }
        _ => None,
    }
}

/// Computes the inner interactive content rectangle of a decorated window.
pub fn window_content_rect(window_rect: Rect, fullscreen: bool) -> Rect {
    if fullscreen {
        window_rect
    } else {
        let header_h = 30.0f32;
        let pad = 3.0f32;
        Rect::new(
            window_rect.x + pad,
            window_rect.y + header_h + 1.0,
            (window_rect.width - pad * 2.0).max(16.0),
            (window_rect.height - header_h - pad - 1.0).max(16.0),
        )
    }
}

/// Utility helper testing whether `(x, y)` lies inside `rect`.
#[inline]
pub(crate) fn point_in_rect(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
}

/// Clips a string safely to at most `max_chars` Unicode characters.
pub(crate) fn clip_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 3 {
        let mut out: String = s.chars().take(max_chars - 2).collect();
        out.push_str("..");
        out
    } else {
        s.chars().take(max_chars).collect()
    }
}
