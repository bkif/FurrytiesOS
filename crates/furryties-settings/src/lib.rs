//! `furryties-settings` — Native FurrytiesOS System Settings & Live Liquid Glass Tuner.
//!
//! Provides versioned, strongly-typed configuration across Appearance, Displays/HDR,
//! Keyboard/XKB (`ch(fr)` default), Network/Firewall, Bluetooth, PipeWire Sound,
//! Performance/Gaming/Local-AI Profiles, and About; live Liquid Glass shader tuning
//! with Matugen HCT theme synthesis; instant fuzzy catalog search; atomic JSON persistence;
//! and bidirectional `furryties-ipc` synchronization.

pub mod diagnostics_page;
pub mod keybind_editor;
pub mod pages;
pub mod schema;
pub mod search;
pub mod shader_tuner;
pub mod tuner;
pub mod wallpaper_studio;

use anyhow::Result;
use furryties_ipc::app_types::{GlassParamsUpdate, ServiceState, SettingsPatch};
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::compute_layout;
use furryties_ui::math::{Rect, Vec2};
use furryties_ui::renderer::pipeline::RenderBatch;
use keybind_editor::KeybindEditor;
use pages::{build_settings_ui, SettingsUiState};
use schema::FurrytiesSettings;
use search::SettingsPage;
use shader_tuner::{GlassShaderUniforms, ShaderTuner};
use std::path::{Path, PathBuf};
use tuner::GlassTuner;
use wallpaper_studio::WallpaperStudio;

/// High-level `furryties-settings` application state coordinating schema, live Glass tuner,
/// Matugen HCT theme preview, Wallpaper Studio, `ch-fr` Keybind Editor, Diagnostics,
/// UI navigation, and atomic config persistence.
pub struct SettingsApp {
    pub settings: FurrytiesSettings,
    pub tuner: GlassTuner,
    pub shader_tuner: ShaderTuner,
    pub wallpaper_studio: WallpaperStudio,
    pub keybind_editor: KeybindEditor,
    pub ui: SettingsUiState,
    pub theme: ThemeTokens,
    pub config_path: PathBuf,
}

impl SettingsApp {
    pub fn new(config_path: impl AsRef<Path>) -> Self {
        let path = config_path.as_ref().to_path_buf();
        let (settings, service_state) = if path.exists() {
            match FurrytiesSettings::load_from_file(&path) {
                Ok(s) => (s, ServiceState::Ready(())),
                Err(e) => (
                    FurrytiesSettings::default(),
                    ServiceState::Error(format!("failed loading config: {e}")),
                ),
            }
        } else {
            (
                FurrytiesSettings::default(),
                ServiceState::HardwareFallback {
                    data: (),
                    reason: format!("config not yet created at {}", path.display()),
                },
            )
        };
        let tuner = GlassTuner::default();
        let theme = tuner.synthesize_live_theme(&settings.appearance);
        let mut shader_tuner = ShaderTuner::default();
        shader_tuner.current = GlassShaderUniforms::from_ipc_uniforms(&theme.glass);
        let wallpaper_studio =
            WallpaperStudio::with_default_dirs(settings.appearance.wallpaper.clone());
        let keybind_editor = KeybindEditor::load_or_default(&KeybindEditor::default_config_path());
        Self {
            settings,
            tuner,
            shader_tuner,
            wallpaper_studio,
            keybind_editor,
            ui: SettingsUiState {
                service_state,
                ..Default::default()
            },
            theme,
            config_path: path,
        }
    }

    pub fn default_config_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("furryties").join("settings.json")
    }

    pub fn navigate(&mut self, page: SettingsPage) {
        self.ui.active_page = page;
        self.ui.search_query.clear();
    }

    pub fn set_search(&mut self, query: impl Into<String>) {
        self.ui.search_query = query.into();
    }

    pub fn apply_glass_preset(&mut self, preset_id: &str) -> Option<GlassParamsUpdate> {
        let patch = self
            .tuner
            .apply_preset(preset_id, &mut self.settings.appearance)?;
        self.refresh_theme();
        self.ui.dirty = true;
        Some(patch)
    }

    pub fn apply_glass_update(&mut self, patch: GlassParamsUpdate) -> GlassParamsUpdate {
        let out = self.tuner.apply_update(patch, &mut self.settings.appearance);
        self.refresh_theme();
        self.ui.dirty = true;
        out
    }

    pub fn apply_patch(&mut self, patch: &SettingsPatch) -> bool {
        let ok = self.settings.apply_patch(patch);
        if ok {
            self.refresh_theme();
            self.ui.dirty = true;
        }
        ok
    }

    pub fn reset_section(&mut self, section: &str) -> bool {
        let ok = self.settings.reset_section(section);
        if ok {
            self.refresh_theme();
            self.ui.dirty = true;
        }
        ok
    }

    pub fn save(&mut self) -> Result<()> {
        self.settings.sanitize();
        self.settings.save_to_file(&self.config_path)?;
        self.ui.dirty = false;
        self.ui.service_state = ServiceState::Ready(());
        Ok(())
    }

    pub fn refresh_theme(&mut self) {
        self.theme = self.tuner.synthesize_live_theme(&self.settings.appearance);
        self.shader_tuner.current = GlassShaderUniforms::from_ipc_uniforms(&self.theme.glass);
    }

    /// Collects a real-time system health & diagnostics snapshot (DRM backend, video wallpaper
    /// decoder, IPC socket latency, and installed workspace binaries).
    pub fn collect_diagnostics(&self) -> diagnostics_page::SystemDiagnosticsSnapshot {
        diagnostics_page::collect_diagnostics(self.settings.appearance.wallpaper.as_deref())
    }

    /// Lists bundled wallpapers with live image dimensions for the Appearance gallery.
    pub fn available_wallpapers(&self) -> Vec<pages::appearance::WallpaperThumbnail> {
        pages::appearance::discover_wallpaper_thumbnails(
            &self.settings.appearance.wallpaper_dir,
            self.settings.appearance.wallpaper.as_deref(),
        )
    }

    /// Selects a new desktop wallpaper, automatically applies a curated built-in Matugen HCT
    /// preset (e.g. `#E8A2B8` for `"Furryties Lulu Pastel"` / `furryties-03.mp4`) or extracts
    /// a harmonized seed color when enabled, updates live theme tokens, and returns the IPC
    /// [`furryties_ipc::protocol::Request::SetWallpaper`] command for immediate broadcast.
    pub fn select_wallpaper(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<furryties_ipc::protocol::Request> {
        let wp_path = path.as_ref().to_path_buf();
        if !wp_path.is_file() {
            anyhow::bail!("wallpaper file does not exist: {}", wp_path.display());
        }
        self.settings.appearance.apply_wallpaper_selection(&wp_path);
        if self.settings.appearance.extract_seed_from_wallpaper
            && furryties_theme::preset_seed_for_wallpaper(&wp_path).is_none()
        {
            if let Ok(tokens) =
                furryties_theme::theme_from_wallpaper(&wp_path, self.settings.appearance.dark_mode)
            {
                self.settings.appearance.seed_hex = tokens.seed_hex;
            }
        }
        self.wallpaper_studio.active_path = Some(wp_path.clone());
        self.refresh_theme();
        self.ui.dirty = true;
        Ok(furryties_ipc::protocol::Request::SetWallpaper(wp_path))
    }

    /// Selects a wallpaper and returns both the [`furryties_ipc::protocol::Request::SetWallpaper`]
    /// command and the paired Matugen HCT [`furryties_ipc::protocol::Request::ApplyTheme`] command
    /// (when seed sync is enabled) so selecting a wallpaper updates both the live looping video
    /// and the Liquid Glass color scheme over `furryties-ipc`.
    pub fn select_wallpaper_ipc_requests(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<(
        furryties_ipc::protocol::Request,
        Option<furryties_ipc::protocol::Request>,
    )> {
        let wp_req = self.select_wallpaper(path)?;
        let theme_req = if self.settings.appearance.extract_seed_from_wallpaper {
            Some(furryties_ipc::protocol::Request::ApplyTheme {
                wallpaper: self.settings.appearance.wallpaper.clone(),
                seed_hex: Some(self.settings.appearance.seed_hex.clone()),
                dark_mode: self.settings.appearance.dark_mode,
            })
        } else {
            None
        };
        Ok((wp_req, theme_req))
    }

    /// Dispatches a UI widget `action_id` (such as one-click wallpaper switching or preset
    /// selection) and returns any resulting IPC request for `furrytiesd` / `furryties-compositor`.
    pub fn handle_action(&mut self, action_id: &str) -> Option<furryties_ipc::protocol::Request> {
        if let Some(raw_path) = action_id.strip_prefix("settings.wallpaper.select:") {
            return self.select_wallpaper(raw_path).ok();
        }
        if let Some(preset_id) = action_id.strip_prefix("settings.glass.preset.") {
            let patch = self.apply_glass_preset(preset_id)?;
            return Some(furryties_ipc::protocol::Request::SetGlassParams(patch));
        }
        match action_id {
            "settings.appearance.dark_mode" => {
                self.settings.appearance.dark_mode = !self.settings.appearance.dark_mode;
                self.refresh_theme();
                self.ui.dirty = true;
                Some(furryties_ipc::protocol::Request::ApplyTheme {
                    wallpaper: self.settings.appearance.wallpaper.clone(),
                    seed_hex: Some(self.settings.appearance.seed_hex.clone()),
                    dark_mode: self.settings.appearance.dark_mode,
                })
            }
            "settings.appearance.extract_seed" => {
                self.settings.appearance.extract_seed_from_wallpaper =
                    !self.settings.appearance.extract_seed_from_wallpaper;
                self.ui.dirty = true;
                None
            }
            "settings.appearance.reduced_motion" => {
                self.settings.appearance.reduced_motion = !self.settings.appearance.reduced_motion;
                self.settings.appearance.sanitize();
                self.ui.dirty = true;
                None
            }
            _ => None,
        }
    }

    /// Renders a single Liquid Glass frame of `furryties-settings` into an `furryties-ui` [`RenderBatch`].
    pub fn render_frame(&self, viewport: Vec2) -> RenderBatch {
        let root = build_settings_ui(&self.settings, &self.tuner, &self.ui, &self.theme);
        let layout = compute_layout(
            &root.to_layout_node(),
            Rect::new(0.0, 0.0, viewport.x, viewport.y),
        );
        let mut batch = RenderBatch::new();
        batch.emit_tree(&root, &layout, &self.theme);
        batch
    }
}
