//! Core `FurrytiesCompositorState` integrating multi-monitor outputs, persistent BSP
//! trees, Master-Stack/Monocle/Floating layouts, scratchpad overlays, Wayland
//! protocols (`xdg`, `layer_shell`, `xwayland`, `session_lock`, `clipboard`, `dnd`,
//! `screencopy`), Swiss-French `ch(fr)` input, gestures, pointer constraints,
//! damage tracking, animations, and Liquid Glass scene graph compilation.

use crate::apps::{
    create_interactive_app, is_builtin_interactive_app, launcher::LauncherApp, power::PowerMenuApp,
    window_content_rect, AppCommand, AppHandle,
};
use crate::backend::output_manager::OutputManager;
use crate::backend::{BackendKind, OutputInfo};
use crate::drm_blitter::{
    hit_test_shell_click, launcher_rect, power_menu_rect, DesktopOverlaySnapshot,
    OverlayLayerSurface, OverlayWindow, ShellClickAction,
};
use crate::input::evdev::{KeyboardDispatch, BTN_LEFT, KEY_ESC};
use crate::input::gestures::GestureRecognizer;
use crate::input::keybinds::{KeybindOutcome, Modifiers, XkbConfig};
use crate::input::pointer_constraints::PointerState;
use crate::input::xkb_ch_fr::{KeyboardLayout, XkbTranslator};
use crate::layout::bsp_tree::{BspTree, SplitAxis};
use crate::layout::floating::ScratchpadRegistry;
use crate::layout::master_stack::{layout_master_stack, layout_monocle, MasterStackConfig};
use crate::layout::tiling::LayoutMode;
use crate::output_hotplug::{
    HotplugEvent, MonitorArrangement, OutputHotplugManager, OutputModeSpec,
};
use crate::overview::{OverviewScope, OverviewState};
use crate::render::animations::CompositorAnimator;
use crate::render::damage::DamageTracker;
use crate::render::glass_pass::GlassRenderPass;
use crate::render::scene_graph::{SceneBuildStats, SceneGraph, SceneLayer, SceneNode, SurfaceMaterial};
use crate::render::wallpaper_pass::WallpaperRenderPass;
use crate::screenshot::CaptureRegionSelector;
use crate::wayland::clipboard::ClipboardBroker;
use crate::wayland::dnd::DndSession;
use crate::wayland::layer_shell::{compute_work_area, LayerSurface};
use crate::wayland::screencopy::ScreencopyManager;
use crate::wayland::session_lock::SessionLockManager;
use crate::wayland::xdg::XdgWindow;
use crate::wayland::xwayland::XWaylandBridge;
use crate::window_rules::WindowRuleEngine;
use furryties_ipc::app_types::{GlassParamsUpdate, KeymapSpec};
use furryties_ipc::compositor_types::DisplayOutput;
use furryties_ipc::protocol::{CompositorAction, Direction};
use furryties_ipc::types::{ThemeTokens, WorkspaceSnapshot};
use furryties_ui::math::Rect;
use furryties_ui::renderer::batch::GpuDrawBatch;
use std::collections::HashMap;

/// Extended workspace layout mode including Monocle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedLayout {
    Bsp,
    MasterStack,
    Monocle,
    Floating,
}

impl ExtendedLayout {
    pub fn next(self) -> Self {
        match self {
            Self::Bsp => Self::MasterStack,
            Self::MasterStack => Self::Monocle,
            Self::Monocle => Self::Floating,
            Self::Floating => Self::Bsp,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bsp => "bsp",
            Self::MasterStack => "master-stack",
            Self::Monocle => "monocle",
            Self::Floating => "floating",
        }
    }

    pub fn to_base(self) -> LayoutMode {
        match self {
            Self::Bsp => LayoutMode::Bsp,
            Self::MasterStack | Self::Monocle => LayoutMode::MasterStack,
            Self::Floating => LayoutMode::Floating,
        }
    }
}

/// Core compositor state orchestrating every display, window, input, and render subsystem.
pub struct FurrytiesCompositorState {
    pub backend: BackendKind,
    pub output: OutputInfo,
    pub outputs: OutputManager,
    pub xkb: XkbConfig,
    pub xkb_translator: XkbTranslator,
    pub gestures: GestureRecognizer,
    pub pointer: PointerState,
    pub active_workspace: u8,
    pub workspace_layouts: HashMap<u8, ExtendedLayout>,
    pub bsp_trees: HashMap<u8, BspTree>,
    pub master_configs: HashMap<u8, MasterStackConfig>,
    pub scratchpads: ScratchpadRegistry,
    pub windows: Vec<XdgWindow>,
    pub focused_window: Option<u64>,
    pub layer_surfaces: Vec<LayerSurface>,
    pub xwayland: XWaylandBridge,
    pub session_lock: SessionLockManager,
    pub clipboard: ClipboardBroker,
    pub dnd: Option<DndSession>,
    pub screencopy: ScreencopyManager,
    pub damage: DamageTracker,
    pub animator: CompositorAnimator,
    pub scene: SceneGraph,
    pub glass_pass: GlassRenderPass,
    pub wallpaper_pass: WallpaperRenderPass,
    pub theme: ThemeTokens,
    pub locked: bool,
    pub launcher_open: bool,
    pub launcher_app: AppHandle,
    pub control_center_open: bool,
    pub ai_drawer_open: bool,
    pub overview_open: bool,
    pub power_menu_open: bool,
    pub power_app: AppHandle,
    pub clipboard_open: bool,
    pub calendar_open: bool,
    pub overview: OverviewState,
    pub window_rules: WindowRuleEngine,
    pub hotplug: OutputHotplugManager,
    pub capture_region: CaptureRegionSelector,
    pub gap_px: f32,
    pub cpu_usage_pct: f32,
    pub mem_usage_pct: f32,
    pub toast_message: Option<String>,
    toast_ttl_secs: f32,
    next_window_id: u64,
}

impl FurrytiesCompositorState {
    pub fn new(backend: BackendKind, output: OutputInfo) -> Self {
        let mut workspace_layouts = HashMap::new();
        let mut bsp_trees = HashMap::new();
        let mut master_configs = HashMap::new();
        for id in 1..=9 {
            workspace_layouts.insert(id, ExtendedLayout::Bsp);
            bsp_trees.insert(id, BspTree::new());
            master_configs.insert(id, MasterStackConfig::default());
        }
        let theme = if furryties_theme::resolve_default_wallpaper_path().is_some() {
            furryties_theme::theme_from_default_wallpaper(true)
        } else {
            ThemeTokens::default()
        };
        let glass_pass = GlassRenderPass::new(output.width, output.height, theme.glass);
        let software_mode =
            backend == BackendKind::Headless || crate::video_wallpaper::detect_software_or_vm_mode();
        let wallpaper_pass = WallpaperRenderPass::new_with_software_mode(
            output.width,
            output.height,
            theme.wallpaper.as_deref(),
            software_mode,
        );
        let damage = DamageTracker::new(output.width, output.height);
        let outputs = OutputManager::new(output.clone());
        let mut hotplug = OutputHotplugManager::new(MonitorArrangement::Horizontal);
        let init_mode = OutputModeSpec {
            width: output.width,
            height: output.height,
            refresh_mhz: output.refresh_mhz,
        };
        hotplug.apply_event(HotplugEvent::Connected {
            connector_id: 1,
            name: output.name.clone(),
            preferred_mode: init_mode,
            available_modes: vec![init_mode],
            scale: output.scale,
        });

        let mut pointer = PointerState::default();
        pointer.position = furryties_ui::math::Vec2::new(
            (output.width as f32) * 0.5,
            (output.height as f32) * 0.5,
        );

        Self {
            backend,
            output,
            outputs,
            xkb: XkbConfig::default(),
            xkb_translator: XkbTranslator::new(KeyboardLayout::ChFr),
            gestures: GestureRecognizer::new(),
            pointer,
            active_workspace: 1,
            workspace_layouts,
            bsp_trees,
            master_configs,
            scratchpads: ScratchpadRegistry::default(),
            windows: Vec::new(),
            focused_window: None,
            layer_surfaces: Vec::new(),
            xwayland: XWaylandBridge::new(0),
            session_lock: SessionLockManager::new(),
            clipboard: ClipboardBroker::default(),
            dnd: None,
            screencopy: ScreencopyManager::new(),
            damage,
            animator: CompositorAnimator::new(),
            scene: SceneGraph::new(),
            glass_pass,
            wallpaper_pass,
            theme,
            locked: false,
            launcher_open: false,
            launcher_app: AppHandle::new(LauncherApp::new()),
            control_center_open: false,
            ai_drawer_open: false,
            overview_open: false,
            power_menu_open: false,
            power_app: AppHandle::new(PowerMenuApp::new()),
            clipboard_open: false,
            calendar_open: false,
            overview: OverviewState::default(),
            window_rules: WindowRuleEngine::with_defaults(),
            hotplug,
            capture_region: CaptureRegionSelector::default(),
            gap_px: 10.0,
            cpu_usage_pct: 0.0,
            mem_usage_pct: 0.0,
            toast_message: None,
            toast_ttl_secs: 0.0,
            next_window_id: 1,
        }
    }

    /// Maps a new `xdg_toplevel` window, applying matching [`WindowRuleEngine`] rules
    /// (floating, workspace assignment, min size, centering) and inserting tiled windows
    /// into the workspace BSP tree.
    pub fn map_window(&mut self, app_id: impl Into<String>, title: impl Into<String>) -> u64 {
        let id = self.next_window_id;
        self.next_window_id += 1;
        let app_id_s = app_id.into();
        let title_s = title.into();
        let work = self.work_area();
        let anchor = self.focused_window;

        let effect = self.window_rules.evaluate(&app_id_s, &title_s);
        let target_ws = effect.workspace.unwrap_or(self.active_workspace);
        let is_floating = effect.floating.unwrap_or(false);

        let initial_rect = if is_floating {
            let w = (effect.min_width.unwrap_or(720) as f32).min(work.width.max(64.0));
            let h = (effect.min_height.unwrap_or(480) as f32).min(work.height.max(64.0));
            if effect.center {
                Rect::new(
                    work.x + (work.width - w).max(0.0) * 0.5,
                    work.y + (work.height - h).max(0.0) * 0.5,
                    w,
                    h,
                )
            } else {
                Rect::new(work.x + 48.0, work.y + 48.0, w, h)
            }
        } else {
            work
        };

        let mut win = XdgWindow::new(id, app_id_s, title_s, target_ws, initial_rect);
        win.floating = is_floating;
        win.app = create_interactive_app(&win.app_id);
        self.windows.push(win);
        if !is_floating {
            if let Some(tree) = self.bsp_trees.get_mut(&target_ws) {
                tree.insert(id, anchor, work);
            }
        }
        if target_ws == self.active_workspace {
            self.focused_window = Some(id);
        }
        self.animator.on_window_mapped(id);
        self.retile_workspace(target_ws);
        self.damage.mark_full_damage();
        id
    }

    /// Reorders `id` to the top of the window stack so focused windows render and
    /// hit-test above overlapping siblings.
    pub fn bring_window_to_front(&mut self, id: u64) {
        if let Some(pos) = self.windows.iter().position(|w| w.id == id) {
            if pos + 1 < self.windows.len() {
                let win = self.windows.remove(pos);
                self.windows.push(win);
            }
        }
    }

    /// Focuses an existing mapped window for `app_id` (preferring the active workspace)
    /// or spawns and maps a fresh interactive window if none is open yet.
    pub fn focus_or_launch_app(&mut self, app_id: &str) -> u64 {
        self.dismiss_all_overlays();
        let existing = self
            .windows
            .iter()
            .rev()
            .find(|w| w.app_id == app_id && w.workspace_id == self.active_workspace)
            .or_else(|| self.windows.iter().rev().find(|w| w.app_id == app_id))
            .map(|w| (w.id, w.workspace_id));

        if let Some((wid, ws_id)) = existing {
            self.active_workspace = ws_id;
            self.focused_window = Some(wid);
            self.bring_window_to_front(wid);
            self.sync_wallpaper_occlusion();
            self.damage.mark_full_damage();
            return wid;
        }

        let title = pretty_app_title(app_id);
        self.map_window(app_id.to_string(), title)
    }

    /// Polls every mapped built-in interactive app (draining PTY output, `/proc` stats, etc.)
    /// without blocking the compositor loop. Returns `true` if any window content changed.
    pub fn tick_interactive_apps(&mut self) -> bool {
        let mut changed = false;
        for win in &mut self.windows {
            if let Some(ref app) = win.app {
                if app.tick() {
                    win.title = app.title();
                    changed = true;
                }
            }
        }
        if changed {
            self.damage.mark_full_damage();
        }
        changed
    }

    /// Closes a window by ID, terminating any backing PTY/interactive app and removing it
    /// from BSP trees, scratchpads, and pointer constraints.
    pub fn close_window(&mut self, id: u64) {
        let ws = self.windows.iter().find(|w| w.id == id).map(|w| w.workspace_id);
        if let Some(win) = self.windows.iter().find(|w| w.id == id) {
            if let Some(ref app) = win.app {
                app.shutdown();
            }
        }
        self.windows.retain(|w| w.id != id);
        if let Some(ws_id) = ws {
            if let Some(tree) = self.bsp_trees.get_mut(&ws_id) {
                tree.remove(id);
            }
        }
        self.scratchpads.unbind_window(id);
        self.pointer.clear_constraint_for_window(id);
        self.animator.on_window_closing(id);

        if self.focused_window == Some(id) {
            self.focused_window = self
                .windows
                .iter()
                .rev()
                .find(|w| w.workspace_id == self.active_workspace)
                .map(|w| w.id);
        }
        if let Some(ws_id) = ws {
            self.retile_workspace(ws_id);
        }
        self.sync_wallpaper_occlusion();
        self.damage.mark_full_damage();
    }

    pub fn work_area(&self) -> Rect {
        if self.layer_surfaces.is_empty() && self.output.height >= 240 {
            let top_inset = 46.0f32;
            let bottom_inset = 70.0f32;
            return Rect::new(
                0.0,
                top_inset,
                self.output.width as f32,
                (self.output.height as f32 - top_inset - bottom_inset).max(64.0),
            );
        }
        compute_work_area(
            self.output.width as f32,
            self.output.height as f32,
            &self.layer_surfaces,
        )
    }

    pub fn retile_workspace(&mut self, workspace_id: u8) {
        let work = self.work_area();
        let mode = self
            .workspace_layouts
            .get(&workspace_id)
            .copied()
            .unwrap_or(ExtendedLayout::Bsp);

        let tiled_ids: Vec<u64> = self
            .windows
            .iter()
            .filter(|w| {
                w.workspace_id == workspace_id
                    && !w.floating
                    && !w.fullscreen
                    && !self.scratchpads.is_scratchpad_hidden(w.id)
            })
            .map(|w| w.id)
            .collect();

        let rects = match mode {
            ExtendedLayout::Bsp => {
                let tree = self.bsp_trees.entry(workspace_id).or_default();
                for &wid in &tiled_ids {
                    if !tree.contains(wid) {
                        tree.insert(wid, None, work);
                    }
                }
                tree.layout(work, self.gap_px)
            }
            ExtendedLayout::MasterStack => {
                let cfg = self
                    .master_configs
                    .get(&workspace_id)
                    .copied()
                    .unwrap_or_default();
                layout_master_stack(&tiled_ids, work, self.gap_px, cfg)
            }
            ExtendedLayout::Monocle => layout_monocle(&tiled_ids, work, self.gap_px),
            ExtendedLayout::Floating => crate::layout::tiling::compute_tiling(
                LayoutMode::Floating,
                &tiled_ids,
                work,
                self.gap_px,
                0.55,
            ),
        };

        let mut any_fullscreen = false;
        for win in &mut self.windows {
            if win.workspace_id != workspace_id {
                continue;
            }
            if win.fullscreen {
                any_fullscreen = true;
                win.geometry.set_target(Rect::new(
                    0.0,
                    0.0,
                    self.output.width as f32,
                    self.output.height as f32,
                ));
            } else if let Some(&rect) = rects.get(&win.id) {
                win.geometry.set_target(rect);
            }
        }
        self.outputs.sync_vrr(any_fullscreen);
        if workspace_id == self.active_workspace {
            self.sync_wallpaper_occlusion();
        }
    }

    /// Returns true if an opaque fullscreen window on the active workspace or active lockscreen
    /// completely occludes the desktop background wallpaper.
    pub fn is_wallpaper_occluded(&self) -> bool {
        if self.locked || self.session_lock.is_locked() {
            return true;
        }
        self.windows.iter().any(|w| {
            w.workspace_id == self.active_workspace
                && w.fullscreen
                && !self.scratchpads.is_scratchpad_hidden(w.id)
        })
    }

    /// Synchronizes live video wallpaper decoding pause state with fullscreen/lockscreen occlusion.
    pub fn sync_wallpaper_occlusion(&mut self) {
        let occluded = self.is_wallpaper_occluded();
        self.wallpaper_pass.set_occluded(occluded);
    }

    /// Returns true if a newly decoded video frame or surface damage requires redrawing.
    pub fn needs_redraw(&self) -> bool {
        self.damage.has_damage() || self.wallpaper_pass.video_engine.has_pending_redraw()
    }

    /// Resizes the primary output and propagates new aspect-fill UV crop & blur pyramid sizing.
    pub fn resize_output(&mut self, width: u32, height: u32) {
        let w = width.max(64);
        let h = height.max(64);
        self.output.width = w;
        self.output.height = h;
        if let Some(out) = self.outputs.find_by_name_mut(&self.output.name) {
            out.mode.width = w;
            out.mode.height = h;
        }
        self.wallpaper_pass.resize(w, h);
        self.glass_pass.resize(w, h);
        self.damage.resize(w, h);
        self.retile_workspace(self.active_workspace);
    }

    /// Unlocks the session and resumes live video wallpaper playback if not otherwise occluded.
    pub fn unlock_session(&mut self, client_pid: u32) -> Result<(), String> {
        self.session_lock.unlock(client_pid)?;
        self.locked = false;
        self.sync_wallpaper_occlusion();
        self.damage.mark_full_damage();
        Ok(())
    }

    /// Steps animations and polls any newly decoded RGBA video frame, returning `true`
    /// when a compositor frame redraw should be scheduled.
    pub fn step_animations(&mut self, dt: f32) -> bool {
        let mut redraw = false;
        if self.wallpaper_pass.poll_video_frame() {
            self.damage.mark_full_damage();
            redraw = true;
        }
        if self.tick_interactive_apps() {
            redraw = true;
        }
        for win in &mut self.windows {
            let before = win.geometry.current();
            let after = win.geometry.step(dt);
            if (before.x - after.x).abs() > 0.25
                || (before.y - after.y).abs() > 0.25
                || (before.width - after.width).abs() > 0.25
                || (before.height - after.height).abs() > 0.25
            {
                self.damage.add_glass_damage(after, self.theme.glass.blur_radius);
                redraw = true;
            }
        }
        if self.overview.step(dt) {
            self.damage.mark_full_damage();
            redraw = true;
        }
        if self.toast_message.is_some() {
            self.toast_ttl_secs -= dt;
            if self.toast_ttl_secs <= 0.0 {
                self.toast_message = None;
                self.toast_ttl_secs = 0.0;
                self.damage.mark_full_damage();
                redraw = true;
            }
        }
        let _ = self.animator.step(dt);
        redraw || self.damage.has_damage()
    }

    pub fn update_theme(&mut self, theme: ThemeTokens) {
        if let Some(ref wp) = theme.wallpaper {
            if self.theme.wallpaper.as_deref() != Some(wp.as_path()) {
                self.wallpaper_pass.set_wallpaper(wp);
            }
        }
        self.glass_pass.update_uniforms(theme.glass);
        self.theme = theme;
        self.sync_wallpaper_occlusion();
        self.damage.mark_full_damage();
        self.wallpaper_pass.video_engine.redraw_notifier().notify_one();
    }

    pub fn set_wallpaper(&mut self, path: &std::path::Path) -> bool {
        let loaded = self.wallpaper_pass.set_wallpaper(path);
        self.theme.wallpaper = self
            .wallpaper_pass
            .active_video_path
            .clone()
            .or_else(|| self.wallpaper_pass.texture.source_path.clone());
        self.sync_wallpaper_occlusion();
        self.damage.mark_full_damage();
        self.wallpaper_pass.video_engine.redraw_notifier().notify_one();
        loaded
    }

    pub fn apply_glass_params(&mut self, patch: &GlassParamsUpdate) {
        if let Some(blur) = patch.blur_radius {
            self.theme.glass.blur_radius = blur.clamp(0.0, 64.0);
        }
        if let Some(ior) = patch.refraction_ior {
            self.theme.glass.refraction_ior = ior.clamp(1.0, 2.2);
        }
        if let Some(chr) = patch.chromatic_offset {
            self.theme.glass.chromatic_offset = chr.clamp(0.0, 0.02);
        }
        if let Some(rad) = patch.corner_radius {
            self.theme.glass.corner_radius = rad.clamp(0.0, 48.0);
        }
        if let Some(alpha) = patch.tint_alpha {
            self.theme.glass.tint_rgba[3] = alpha.clamp(0.05, 1.0);
        }
        self.glass_pass.update_uniforms(self.theme.glass);
        self.damage.mark_full_damage();
    }

    pub fn apply_keymap(&mut self, spec: &KeymapSpec) {
        self.xkb.layout = spec.layout.clone();
        self.xkb.variant = spec.variant.clone();
        self.xkb.options = spec.options.clone();
        self.xkb_translator.layout = match (spec.layout.as_str(), spec.variant.as_str()) {
            ("ch", "de") => KeyboardLayout::DeCh,
            ("us", _) => KeyboardLayout::Us,
            _ => KeyboardLayout::ChFr,
        };
    }

    /// Executes any [`CompositorAction`] received via keybinds, gestures, or IPC.
    pub fn apply_action(&mut self, action: CompositorAction) {
        match action {
            CompositorAction::SwitchWorkspace { id } if (1..=9).contains(&id) => {
                let prev = self.active_workspace;
                self.active_workspace = id;
                self.gestures.current_workspace = id;
                self.animator.on_workspace_switch(prev, id);
                self.focused_window = self
                    .windows
                    .iter()
                    .rev()
                    .find(|w| w.workspace_id == id && !self.scratchpads.is_scratchpad_hidden(w.id))
                    .map(|w| w.id);
                self.sync_wallpaper_occlusion();
                self.damage.mark_full_damage();
            }
            CompositorAction::MoveWindowToWorkspace {
                window_id,
                workspace_id,
            } if (1..=9).contains(&workspace_id) => {
                let target_id = window_id.or(self.focused_window);
                if let Some(wid) = target_id {
                    let old_ws = self
                        .windows
                        .iter()
                        .find(|w| w.id == wid)
                        .map(|w| w.workspace_id);
                    if let Some(win) = self.windows.iter_mut().find(|w| w.id == wid) {
                        win.workspace_id = workspace_id;
                    }
                    if let Some(old) = old_ws {
                        if let Some(t) = self.bsp_trees.get_mut(&old) {
                            t.remove(wid);
                        }
                        self.retile_workspace(old);
                    }
                    let work = self.work_area();
                    if let Some(t) = self.bsp_trees.get_mut(&workspace_id) {
                        t.insert(wid, None, work);
                    }
                    self.retile_workspace(workspace_id);
                }
            }
            CompositorAction::CloseFocusedWindow => {
                if let Some(id) = self.focused_window {
                    self.close_window(id);
                }
            }
            CompositorAction::ToggleFullscreen => {
                if let Some(id) = self.focused_window {
                    if let Some(win) = self.windows.iter_mut().find(|w| w.id == id) {
                        win.fullscreen = !win.fullscreen;
                    }
                    self.retile_workspace(self.active_workspace);
                }
            }
            CompositorAction::ToggleFloating => {
                if let Some(id) = self.focused_window {
                    let mut now_floating = false;
                    if let Some(win) = self.windows.iter_mut().find(|w| w.id == id) {
                        win.floating = !win.floating;
                        now_floating = win.floating;
                    }
                    if now_floating {
                        if let Some(t) = self.bsp_trees.get_mut(&self.active_workspace) {
                            t.remove(id);
                        }
                    } else {
                        let work = self.work_area();
                        if let Some(t) = self.bsp_trees.get_mut(&self.active_workspace) {
                            t.insert(id, None, work);
                        }
                    }
                    self.retile_workspace(self.active_workspace);
                }
            }
            CompositorAction::CycleLayout => {
                let entry = self
                    .workspace_layouts
                    .entry(self.active_workspace)
                    .or_insert(ExtendedLayout::Bsp);
                *entry = entry.next();
                self.retile_workspace(self.active_workspace);
            }
            CompositorAction::FocusWindow { window_id } => {
                if let Some(ws_id) = self
                    .windows
                    .iter()
                    .find(|w| w.id == window_id)
                    .map(|w| w.workspace_id)
                {
                    self.active_workspace = ws_id;
                    self.focused_window = Some(window_id);
                    self.bring_window_to_front(window_id);
                    self.sync_wallpaper_occlusion();
                    self.damage.mark_full_damage();
                }
            }
            CompositorAction::FocusDirection(dir) => {
                if let Some(cur) = self.focused_window {
                    let work = self.work_area();
                    if let Some(tree) = self.bsp_trees.get(&self.active_workspace) {
                        if let Some(neighbor) = tree.find_neighbor(cur, dir, work, self.gap_px) {
                            self.focused_window = Some(neighbor);
                        }
                    }
                }
            }
            CompositorAction::SwapDirection(dir) => {
                if let Some(cur) = self.focused_window {
                    let work = self.work_area();
                    let neighbor = self
                        .bsp_trees
                        .get(&self.active_workspace)
                        .and_then(|t| t.find_neighbor(cur, dir, work, self.gap_px));
                    if let Some(other) = neighbor {
                        if let Some(tree) = self.bsp_trees.get_mut(&self.active_workspace) {
                            tree.swap_windows(cur, other);
                        }
                        self.retile_workspace(self.active_workspace);
                    }
                }
            }
            CompositorAction::ResizeFocused { delta_x, delta_y } => {
                if let Some(cur) = self.focused_window {
                    let mode = self
                        .workspace_layouts
                        .get(&self.active_workspace)
                        .copied()
                        .unwrap_or(ExtendedLayout::Bsp);
                    match mode {
                        ExtendedLayout::Bsp => {
                            if let Some(tree) = self.bsp_trees.get_mut(&self.active_workspace) {
                                if delta_x != 0 {
                                    tree.resize_window(
                                        cur,
                                        SplitAxis::Vertical,
                                        delta_x as f32 / self.output.width.max(1) as f32,
                                    );
                                }
                                if delta_y != 0 {
                                    tree.resize_window(
                                        cur,
                                        SplitAxis::Horizontal,
                                        delta_y as f32 / self.output.height.max(1) as f32,
                                    );
                                }
                            }
                        }
                        ExtendedLayout::MasterStack => {
                            if let Some(cfg) = self.master_configs.get_mut(&self.active_workspace) {
                                cfg.adjust_ratio(delta_x as f32 / self.output.width.max(1) as f32);
                            }
                        }
                        _ => {}
                    }
                    self.retile_workspace(self.active_workspace);
                }
            }
            CompositorAction::ToggleScratchpad => {
                if let Some((wid, visible)) = self.scratchpads.toggle("default") {
                    if visible {
                        let work = self.work_area();
                        if let Some(rect) = self.scratchpads.overlay_rect("default", work) {
                            if let Some(w) = self.windows.iter_mut().find(|w| w.id == wid) {
                                w.workspace_id = self.active_workspace;
                                w.floating = true;
                                w.geometry.set_target(rect);
                            }
                        }
                        self.focused_window = Some(wid);
                    }
                    self.retile_workspace(self.active_workspace);
                    self.damage.mark_full_damage();
                }
            }
            CompositorAction::ToggleOverview => {
                self.overview_open = !self.overview_open;
                self.animator
                    .overview_zoom
                    .set_target(if self.overview_open { 1.0 } else { 0.0 });
                if self.overview_open {
                    let viewport = Rect::new(
                        0.0,
                        0.0,
                        self.output.width as f32,
                        self.output.height as f32,
                    );
                    self.overview.open(
                        viewport,
                        self.active_workspace,
                        self.focused_window,
                        &self.windows,
                        OverviewScope::AllWorkspaces,
                    );
                } else {
                    self.overview.close();
                }
                self.damage.mark_full_damage();
            }
            CompositorAction::LockSession => {
                self.locked = true;
                let names: Vec<String> = self
                    .outputs
                    .outputs()
                    .iter()
                    .map(|o| o.name.clone())
                    .collect();
                let _ = self.session_lock.begin_lock(std::process::id(), &names);
                self.sync_wallpaper_occlusion();
                self.damage.mark_full_damage();
            }
            CompositorAction::ToggleLauncher => {
                self.launcher_open = !self.launcher_open;
                self.damage.mark_full_damage();
            }
            CompositorAction::ToggleControlCenter => {
                self.control_center_open = !self.control_center_open;
                self.damage.mark_full_damage();
            }
            CompositorAction::ToggleAiDrawer => {
                self.ai_drawer_open = !self.ai_drawer_open;
                self.damage.mark_full_damage();
            }
            CompositorAction::SetOutputScale {
                output,
                scale_millis,
            } => {
                let scale = (scale_millis as f32 / 1000.0).clamp(0.5, 4.0);
                if let Some(out) = self.outputs.find_by_name_mut(&output) {
                    out.scale = scale;
                }
                if self.output.name == output {
                    self.output.scale = scale;
                    self.wallpaper_pass.resize(self.output.width, self.output.height);
                }
                self.retile_workspace(self.active_workspace);
                self.damage.mark_full_damage();
            }
            CompositorAction::PauseWallpaper => {
                self.wallpaper_pass.pause_video();
            }
            CompositorAction::ResumeWallpaper => {
                self.wallpaper_pass.resume_video();
                self.sync_wallpaper_occlusion();
                self.damage.mark_full_damage();
            }
            CompositorAction::ReloadConfig => {
                let rules_path = WindowRuleEngine::default_config_path();
                self.window_rules = WindowRuleEngine::load_or_default(&rules_path);
                if furryties_theme::resolve_default_wallpaper_path().is_some() {
                    let reloaded =
                        furryties_theme::theme_from_default_wallpaper(self.theme.dark_mode);
                    self.update_theme(reloaded);
                } else {
                    self.glass_pass.update_uniforms(self.theme.glass);
                    self.wallpaper_pass
                        .resize(self.output.width, self.output.height);
                    self.damage.mark_full_damage();
                }
            }
            CompositorAction::SwitchWorkspace { .. }
            | CompositorAction::MoveWindowToWorkspace { .. } => {}
        }
    }

    /// Compiles the current frame into a Z-sorted Liquid Glass [`GpuDrawBatch`].
    pub fn build_frame_batch(&mut self) -> (GpuDrawBatch, SceneBuildStats) {
        self.scene.clear();
        let viewport = Rect::new(0.0, 0.0, self.output.width as f32, self.output.height as f32);

        // Background wallpaper layer (rendered by `WallpaperRenderPass` behind all Liquid Glass)
        self.scene.push(SceneNode {
            id: 0,
            layer: SceneLayer::Background,
            rect: viewport,
            corner_radius: 0.0,
            opacity: 1.0,
            focused: false,
            material: SurfaceMaterial::Wallpaper,
        });

        // Active workspace windows
        for win in &self.windows {
            if win.workspace_id != self.active_workspace
                || self.scratchpads.is_scratchpad_hidden(win.id)
            {
                continue;
            }
            let layer = if win.fullscreen {
                SceneLayer::Fullscreen
            } else if win.floating {
                SceneLayer::FloatingWindows
            } else {
                SceneLayer::TiledWindows
            };
            self.scene.push(SceneNode {
                id: win.id,
                layer,
                rect: win.geometry.current(),
                corner_radius: if win.fullscreen {
                    0.0
                } else {
                    self.theme.glass.corner_radius
                },
                opacity: self.animator.window_opacity(win.id),
                focused: self.focused_window == Some(win.id),
                material: SurfaceMaterial::OpaqueClient,
            });
        }

        // Shell glass overlays
        if self.launcher_open {
            self.scene.push(SceneNode {
                id: u64::MAX - 1,
                layer: SceneLayer::Overlay,
                rect: Rect::new(
                    viewport.width * 0.25,
                    viewport.height * 0.16,
                    viewport.width * 0.5,
                    420.0,
                ),
                corner_radius: 20.0,
                opacity: 1.0,
                focused: true,
                material: SurfaceMaterial::LiquidGlass,
            });
        }

        if self.locked || self.session_lock.is_locked() {
            self.scene.push(SceneNode {
                id: u64::MAX,
                layer: SceneLayer::LockScreen,
                rect: viewport,
                corner_radius: 0.0,
                opacity: 1.0,
                focused: true,
                material: SurfaceMaterial::LiquidGlass,
            });
        }

        self.scene
            .compile(viewport, &self.theme, self.locked || self.session_lock.is_locked())
    }

    pub fn output_snapshots(&self) -> Vec<DisplayOutput> {
        self.outputs
            .outputs()
            .iter()
            .map(|o| DisplayOutput {
                name: o.name.clone(),
                width: o.mode.width,
                height: o.mode.height,
                refresh_hz: o.mode.refresh_mhz as f32 / 1000.0,
                scale: o.scale,
                focused: o.primary,
            })
            .collect()
    }

    pub fn workspace_snapshots(&self) -> Vec<WorkspaceSnapshot> {
        (1..=9)
            .map(|id| {
                let layout = self
                    .workspace_layouts
                    .get(&id)
                    .copied()
                    .unwrap_or(ExtendedLayout::Bsp)
                    .as_str()
                    .to_string();
                let windows = self
                    .windows
                    .iter()
                    .filter(|w| w.workspace_id == id)
                    .map(|w| w.to_window_info(self.focused_window == Some(w.id)))
                    .collect();
                WorkspaceSnapshot {
                    id,
                    name: id.to_string(),
                    active: self.active_workspace == id,
                    layout,
                    windows,
                }
            })
            .collect()
    }

    /// Displays a transient status pill below the TopBar for ~2.5 seconds.
    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast_message = Some(msg.into());
        self.toast_ttl_secs = 2.5;
        self.damage.mark_full_damage();
    }

    /// Closes all active shell overlays (and unlocks a local lockscreen overlay on Escape).
    pub fn dismiss_all_overlays(&mut self) -> bool {
        let mut changed = false;
        if self.locked {
            let _ = self.unlock_session(std::process::id());
            changed = true;
        }
        for flag in [
            &mut self.launcher_open,
            &mut self.control_center_open,
            &mut self.ai_drawer_open,
            &mut self.power_menu_open,
            &mut self.clipboard_open,
            &mut self.calendar_open,
        ] {
            if *flag {
                *flag = false;
                changed = true;
            }
        }
        if self.overview_open {
            self.overview_open = false;
            self.overview.close();
            self.animator.overview_zoom.set_target(0.0);
            changed = true;
        }
        if changed {
            self.damage.mark_full_damage();
        }
        changed
    }

    /// Executes a matched [`KeybindOutcome`] from `/dev/input/event*` keyboard input.
    /// Returns `Some(binary_name)` when the caller should spawn an external application.
    pub fn handle_keybind_outcome(&mut self, outcome: KeybindOutcome) -> Option<String> {
        match outcome {
            KeybindOutcome::Spawn(bin) => {
                self.launcher_open = false;
                self.power_menu_open = false;
                self.overview_open = false;
                self.overview.close();
                let title = pretty_app_title(&bin);
                self.map_window(bin.clone(), title);
                self.set_toast(format!("LAUNCHING {}", bin.to_ascii_uppercase()));
                Some(bin)
            }
            KeybindOutcome::Action(action) => {
                if matches!(
                    action,
                    CompositorAction::ToggleLauncher
                        | CompositorAction::ToggleControlCenter
                        | CompositorAction::ToggleAiDrawer
                        | CompositorAction::ToggleOverview
                ) {
                    self.power_menu_open = false;
                    self.clipboard_open = false;
                    self.calendar_open = false;
                }
                self.apply_action(action);
                None
            }
            KeybindOutcome::TogglePowerMenu => {
                self.power_menu_open = !self.power_menu_open;
                if self.power_menu_open {
                    self.launcher_open = false;
                    self.control_center_open = false;
                    self.ai_drawer_open = false;
                    self.clipboard_open = false;
                    self.calendar_open = false;
                }
                self.damage.mark_full_damage();
                None
            }
            KeybindOutcome::ToggleClipboardHistory => {
                self.clipboard_open = !self.clipboard_open;
                if self.clipboard_open {
                    self.calendar_open = false;
                }
                self.damage.mark_full_damage();
                None
            }
            KeybindOutcome::ToggleCalendarMedia => {
                self.calendar_open = !self.calendar_open;
                if self.calendar_open {
                    self.clipboard_open = false;
                }
                self.damage.mark_full_damage();
                None
            }
            KeybindOutcome::DismissOverlay => {
                self.dismiss_all_overlays();
                None
            }
        }
    }

    /// Executes a [`KeyboardDispatch`] from `/dev/input/event*`, handling global keybinds
    /// and routing typed characters / navigation keys into the active overlay or focused window.
    pub fn handle_keyboard_dispatch(&mut self, dispatch: KeyboardDispatch) -> Option<String> {
        match dispatch {
            KeyboardDispatch::Keybind(KeybindOutcome::DismissOverlay) => {
                if self.dismiss_all_overlays() {
                    return None;
                }
                if let Some(fid) = self.focused_window {
                    if let Some(app) = self
                        .windows
                        .iter()
                        .find(|w| w.id == fid)
                        .and_then(|w| w.app.clone())
                    {
                        let cmd = app.handle_key(KEY_ESC, Modifiers::default(), None);
                        if let Some(win) = self.windows.iter_mut().find(|w| w.id == fid) {
                            win.title = app.title();
                        }
                        self.damage.mark_full_damage();
                        return self.apply_app_command(Some(fid), cmd);
                    }
                }
                None
            }
            KeyboardDispatch::Keybind(outcome) => self.handle_keybind_outcome(outcome),
            KeyboardDispatch::AppKey { keycode, mods, ch } => {
                if self.locked || self.session_lock.is_locked() {
                    return None;
                }
                if self.power_menu_open {
                    let cmd = self.power_app.handle_key(keycode, mods, ch);
                    self.damage.mark_full_damage();
                    return self.apply_app_command(None, cmd);
                }
                if self.launcher_open {
                    let cmd = self.launcher_app.handle_key(keycode, mods, ch);
                    self.damage.mark_full_damage();
                    return self.apply_app_command(None, cmd);
                }
                if let Some(fid) = self.focused_window {
                    if let Some(app) = self
                        .windows
                        .iter()
                        .find(|w| w.id == fid)
                        .and_then(|w| w.app.clone())
                    {
                        let cmd = app.handle_key(keycode, mods, ch);
                        if let Some(win) = self.windows.iter_mut().find(|w| w.id == fid) {
                            win.title = app.title();
                        }
                        self.damage.mark_full_damage();
                        return self.apply_app_command(Some(fid), cmd);
                    }
                }
                None
            }
        }
    }

    /// Executes an [`AppCommand`] emitted by an interactive built-in application or overlay.
    pub fn apply_app_command(
        &mut self,
        source_window: Option<u64>,
        cmd: AppCommand,
    ) -> Option<String> {
        match cmd {
            AppCommand::None => None,
            AppCommand::LaunchApp(app_id) => match app_id.as_str() {
                "furryties-power" => self.handle_keybind_outcome(KeybindOutcome::TogglePowerMenu),
                "furryties-launcher" => self.handle_keybind_outcome(KeybindOutcome::Action(
                    CompositorAction::ToggleLauncher,
                )),
                _ => {
                    self.focus_or_launch_app(&app_id);
                    self.set_toast(format!("OPENED {}", pretty_app_title(&app_id).to_ascii_uppercase()));
                    if is_builtin_interactive_app(&app_id) {
                        None
                    } else {
                        Some(app_id)
                    }
                }
            },
            AppCommand::OpenFileInEditor(path) => {
                let wid = self.focus_or_launch_app("furryties-code");
                if let Some(app) = self
                    .windows
                    .iter()
                    .find(|w| w.id == wid)
                    .and_then(|w| w.app.clone())
                {
                    let ok = app.open_path(&path);
                    if let Some(win) = self.windows.iter_mut().find(|w| w.id == wid) {
                        win.title = app.title();
                    }
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    if ok {
                        self.set_toast(format!("OPENED {fname} IN CODE"));
                    } else {
                        self.set_toast(format!("FAILED TO OPEN {fname}"));
                    }
                }
                self.damage.mark_full_damage();
                None
            }
            AppCommand::SetWallpaper(path) => {
                let _ = self.set_wallpaper(&path);
                if let Ok(mut tokens) =
                    furryties_theme::theme_from_wallpaper_with_preset(&path, self.theme.dark_mode)
                {
                    tokens.wallpaper = Some(path.clone());
                    self.glass_pass.update_uniforms(tokens.glass);
                    self.theme = tokens;
                }
                persist_wallpaper_theme_toml(&path);
                let fname = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("wallpaper");
                self.set_toast(format!("WALLPAPER: {fname}"));
                self.damage.mark_full_damage();
                None
            }
            AppCommand::ApplyThemePreset {
                seed_hex,
                dark_mode,
            } => {
                if let Ok(mut tokens) = furryties_theme::theme_from_hex(&seed_hex, dark_mode) {
                    tokens.wallpaper = self.theme.wallpaper.clone();
                    self.glass_pass.update_uniforms(tokens.glass);
                    self.theme = tokens;
                    self.set_toast(format!(
                        "THEME {} ({})",
                        seed_hex,
                        if dark_mode { "DARK" } else { "LIGHT" }
                    ));
                    self.damage.mark_full_damage();
                }
                None
            }
            AppCommand::RunInTerminal(command) => {
                self.dismiss_all_overlays();
                let wid = self.map_window("furryties-term", "Furryties Terminal");
                if let Some(app) = self
                    .windows
                    .iter()
                    .find(|w| w.id == wid)
                    .and_then(|w| w.app.clone())
                {
                    let _ = app.send_command(&command);
                }
                self.set_toast(format!("RUN: {command}"));
                self.damage.mark_full_damage();
                None
            }
            AppCommand::CloseSelf => {
                if let Some(wid) = source_window {
                    self.close_window(wid);
                } else {
                    self.dismiss_all_overlays();
                }
                None
            }
            AppCommand::Toast(msg) => {
                self.set_toast(msg);
                None
            }
            AppCommand::PowerReboot => {
                self.power_menu_open = false;
                self.set_toast("REBOOTING SYSTEM...");
                spawn_detached_system_cmd("systemctl", &["reboot"]);
                None
            }
            AppCommand::PowerShutdown => {
                self.power_menu_open = false;
                self.set_toast("SHUTTING DOWN SYSTEM...");
                spawn_detached_system_cmd("systemctl", &["poweroff"]);
                None
            }
            AppCommand::PowerSwitchTty2 => {
                self.power_menu_open = false;
                self.set_toast("SWITCHING TO TTY2...");
                spawn_detached_system_cmd("chvt", &["2"]);
                None
            }
            AppCommand::PowerLockSession => {
                self.power_menu_open = false;
                self.apply_action(CompositorAction::LockSession);
                None
            }
        }
    }

    /// Updates cursor position from an absolute pointer device (e.g., VirtualBox USB tablet)
    /// using normalized `[0.0, 1.0]` axis coordinates.
    pub fn apply_pointer_absolute(&mut self, norm_x: Option<f32>, norm_y: Option<f32>) {
        let max_x = self.output.width.saturating_sub(1) as f32;
        let max_y = self.output.height.saturating_sub(1) as f32;
        if let Some(nx) = norm_x {
            self.pointer.position.x = (nx.clamp(0.0, 1.0) * max_x).clamp(0.0, max_x);
        }
        if let Some(ny) = norm_y {
            self.pointer.position.y = (ny.clamp(0.0, 1.0) * max_y).clamp(0.0, max_y);
        }
        self.damage.mark_full_damage();
    }

    /// Handles a mouse button event at the current cursor position, routing clicks to
    /// the TopBar, Dock, Overlays, and interactive mapped windows. Returns `Some(binary)`
    /// when an external application should be spawned.
    pub fn handle_pointer_click(&mut self, button_code: u16, pressed: bool) -> Option<String> {
        if !pressed || button_code != BTN_LEFT {
            return None;
        }
        let px = self.pointer.position.x;
        let py = self.pointer.position.y;
        let snap = self.build_desktop_overlay_snapshot();
        let action = hit_test_shell_click(px, py, &snap)?;
        match action {
            ShellClickAction::SwitchWorkspace(ws) => {
                self.apply_action(CompositorAction::SwitchWorkspace { id: ws });
                None
            }
            ShellClickAction::ToggleLauncher => {
                self.handle_keybind_outcome(KeybindOutcome::Action(
                    CompositorAction::ToggleLauncher,
                ))
            }
            ShellClickAction::ToggleControlCenter => {
                self.handle_keybind_outcome(KeybindOutcome::Action(
                    CompositorAction::ToggleControlCenter,
                ))
            }
            ShellClickAction::TogglePowerMenu => {
                self.handle_keybind_outcome(KeybindOutcome::TogglePowerMenu)
            }
            ShellClickAction::SpawnApp(bin) => {
                self.handle_keybind_outcome(KeybindOutcome::Spawn(bin))
            }
            ShellClickAction::DockLaunchApp(bin) => {
                self.focus_or_launch_app(&bin);
                self.set_toast(format!(
                    "OPENED {}",
                    pretty_app_title(&bin).to_ascii_uppercase()
                ));
                if is_builtin_interactive_app(&bin) {
                    None
                } else {
                    Some(bin)
                }
            }
            ShellClickAction::LauncherClick { x, y } => {
                let lr = launcher_rect(self.output.width, self.output.height);
                let cmd = self.launcher_app.handle_click(x, y, lr);
                self.damage.mark_full_damage();
                self.apply_app_command(None, cmd)
            }
            ShellClickAction::PowerMenuClick { x, y } => {
                let pr = power_menu_rect(self.output.width, self.output.height);
                let cmd = self.power_app.handle_click(x, y, pr);
                self.damage.mark_full_damage();
                self.apply_app_command(None, cmd)
            }
            ShellClickAction::LockSession => {
                self.power_menu_open = false;
                self.apply_action(CompositorAction::LockSession);
                None
            }
            ShellClickAction::DismissOverlays => {
                self.dismiss_all_overlays();
                None
            }
            ShellClickAction::FocusWindow(id) => {
                self.apply_action(CompositorAction::FocusWindow { window_id: id });
                let hit_info = self.windows.iter().find(|w| w.id == id).map(|w| {
                    (w.geometry.current(), w.fullscreen, w.app.clone())
                });
                if let Some((win_rect, fullscreen, Some(app))) = hit_info {
                    let content = window_content_rect(win_rect, fullscreen);
                    if px >= content.x
                        && px <= content.x + content.width
                        && py >= content.y
                        && py <= content.y + content.height
                    {
                        let cmd = app.handle_click(px, py, content);
                        if let Some(win) = self.windows.iter_mut().find(|w| w.id == id) {
                            win.title = app.title();
                        }
                        self.damage.mark_full_damage();
                        return self.apply_app_command(Some(id), cmd);
                    }
                }
                None
            }
            ShellClickAction::CloseWindow(id) => {
                self.close_window(id);
                None
            }
        }
    }

    /// Builds an immutable [`DesktopOverlaySnapshot`] for compositing layer-shell surfaces,
    /// interactive application windows, Liquid Glass chrome, overlays, and the software cursor
    /// onto `Xrgb8888Canvas`.
    pub fn build_desktop_overlay_snapshot(&self) -> DesktopOverlaySnapshot {
        let mut occupied_mask: u16 = 0;
        for win in &self.windows {
            if (1..=9).contains(&win.workspace_id) {
                occupied_mask |= 1u16 << win.workspace_id;
            }
        }

        let windows: Vec<OverlayWindow> = self
            .windows
            .iter()
            .filter(|w| {
                w.workspace_id == self.active_workspace
                    && !self.scratchpads.is_scratchpad_hidden(w.id)
            })
            .map(|w| OverlayWindow {
                id: w.id,
                app_id: w.app_id.clone(),
                title: w.title.clone(),
                rect: w.geometry.current(),
                focused: self.focused_window == Some(w.id),
                floating: w.floating,
                fullscreen: w.fullscreen,
                opacity: self.animator.window_opacity(w.id),
                buffer: w.buffer.clone(),
                app: w.app.clone(),
            })
            .collect();

        let layer_surfaces: Vec<OverlayLayerSurface> = self
            .layer_surfaces
            .iter()
            .map(|ls| OverlayLayerSurface {
                id: ls.id,
                namespace: ls.namespace.clone(),
                plane: ls.plane,
                rect: ls.rect,
                opacity: ls.opacity,
                buffer: ls.buffer.clone(),
            })
            .collect();

        let focused_title = self
            .focused_window
            .and_then(|fid| self.windows.iter().find(|w| w.id == fid))
            .map(|w| w.title.clone())
            .unwrap_or_default();

        let layout_name = match self
            .workspace_layouts
            .get(&self.active_workspace)
            .copied()
            .unwrap_or(ExtendedLayout::Bsp)
        {
            ExtendedLayout::Bsp => "BSP",
            ExtendedLayout::MasterStack => "MST",
            ExtendedLayout::Monocle => "MON",
            ExtendedLayout::Floating => "FLT",
        }
        .to_string();

        let xkb_label = match self.xkb_translator.layout {
            KeyboardLayout::ChFr => "CH-FR",
            KeyboardLayout::Us => "US",
            KeyboardLayout::DeCh => "CH-DE",
        }
        .to_string();

        DesktopOverlaySnapshot {
            output_width: self.output.width,
            output_height: self.output.height,
            active_workspace: self.active_workspace,
            occupied_workspaces_mask: occupied_mask,
            layout_name,
            focused_title,
            clock_hhmm: chrono::Local::now().format("%H:%M").to_string(),
            cpu_pct: self.cpu_usage_pct,
            mem_pct: self.mem_usage_pct,
            xkb_label,
            glass_tint: self.theme.glass.tint_rgba,
            glass_rim: self.theme.glass.specular_rim_rgba,
            accent_rgb: parse_hex_rgb(&self.theme.primary),
            corner_radius: self.theme.glass.corner_radius,
            dark_mode: self.theme.dark_mode,
            seed_hex: self.theme.seed_hex.clone(),
            active_wallpaper: self
                .theme
                .wallpaper
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            windows,
            layer_surfaces,
            launcher_open: self.launcher_open,
            launcher_app: Some(self.launcher_app.clone()),
            control_center_open: self.control_center_open,
            ai_drawer_open: self.ai_drawer_open,
            overview_open: self.overview_open,
            power_menu_open: self.power_menu_open,
            power_app: Some(self.power_app.clone()),
            clipboard_open: self.clipboard_open,
            calendar_open: self.calendar_open,
            locked: self.locked || self.session_lock.is_locked(),
            cursor_x: self.pointer.position.x,
            cursor_y: self.pointer.position.y,
            cursor_visible: self.pointer.visible,
            toast_message: self.toast_message.clone(),
        }
    }
}

fn spawn_detached_system_cmd(program: &str, args: &[&str]) {
    let _ = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn persist_wallpaper_theme_toml(path: &std::path::Path) {
    let cfg_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    let Some(base) = cfg_dir else {
        return;
    };
    let dir = base.join("furryties");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mode = if furryties_theme::is_video_wallpaper_ext(path) {
        "video"
    } else {
        "image"
    };
    let content = format!(
        "wallpaper = \"{}\"\nwallpaper_mode = \"{}\"\nloop_video = true\nvideo_fps = 24\n",
        path.display(),
        mode
    );
    let _ = std::fs::write(dir.join("theme.toml"), content);
}

fn pretty_app_title(bin: &str) -> String {
    match bin {
        "furryties-term" => "Furryties Terminal".into(),
        "furryties-files" => "Furryties Files".into(),
        "furryties-monitor" => "Furryties Monitor".into(),
        "furryties-settings" => "Furryties Settings".into(),
        "furryties-code" => "Furryties Code".into(),
        "furryties-ai" => "Furryties AI".into(),
        "firefox" => "Firefox".into(),
        "steam" => "Steam".into(),
        other => other.to_string(),
    }
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    [208, 188, 255]
}

/// Helper verifying directional focus transitions stay valid.
pub fn opposite_direction(d: Direction) -> Direction {
    match d {
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
    }
}
