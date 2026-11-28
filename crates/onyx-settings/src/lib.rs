//! `onyx-settings` — Native Onyx OS System Settings & Live Liquid Glass Tuner.
//!
//! Provides versioned, strongly-typed configuration across Appearance, Displays/HDR,
//! Keyboard/XKB (`ch(fr)` default), Network/Firewall, Bluetooth, PipeWire Sound,
//! Performance/Gaming/Local-AI Profiles, and About; live Liquid Glass shader tuning
//! with Matugen HCT theme synthesis; instant fuzzy catalog search; atomic JSON persistence;
//! and bidirectional `onyx-ipc` synchronization.

pub mod pages;
pub mod schema;
pub mod search;
pub mod tuner;

use anyhow::Result;
use onyx_ipc::app_types::{GlassParamsUpdate, ServiceState, SettingsPatch};
use onyx_ipc::types::ThemeTokens;
use onyx_ui::layout::compute_layout;
use onyx_ui::math::{Rect, Vec2};
use onyx_ui::renderer::pipeline::RenderBatch;
use pages::{build_settings_ui, SettingsUiState};
use schema::OnyxSettings;
use search::SettingsPage;
use std::path::{Path, PathBuf};
use tuner::GlassTuner;

/// High-level `onyx-settings` application state coordinating schema, live Glass tuner,
/// Matugen HCT theme preview, UI navigation, and atomic config persistence.
pub struct SettingsApp {
    pub settings: OnyxSettings,
    pub tuner: GlassTuner,
    pub ui: SettingsUiState,
    pub theme: ThemeTokens,
    pub config_path: PathBuf,
}

impl SettingsApp {
    pub fn new(config_path: impl AsRef<Path>) -> Self {
        let path = config_path.as_ref().to_path_buf();
        let (settings, service_state) = if path.exists() {
            match OnyxSettings::load_from_file(&path) {
                Ok(s) => (s, ServiceState::Ready(())),
                Err(e) => (
                    OnyxSettings::default(),
                    ServiceState::Error(format!("failed loading config: {e}")),
                ),
            }
        } else {
            (
                OnyxSettings::default(),
                ServiceState::HardwareFallback {
                    data: (),
                    reason: format!("config not yet created at {}", path.display()),
                },
            )
        };
        let tuner = GlassTuner::default();
        let theme = tuner.synthesize_live_theme(&settings.appearance);
        Self {
            settings,
            tuner,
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
        base.join("onyx").join("settings.json")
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
    }

    /// Renders a single Liquid Glass frame of `onyx-settings` into an `onyx-ui` [`RenderBatch`].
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
