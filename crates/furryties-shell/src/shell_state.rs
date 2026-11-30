//! Central `ShellState` state machine coordinating all `furryties-shell` surfaces,
//! IPC `Event` ingestion, outbound `Request` queue, overlay mutual-exclusivity,
//! and 60fps `RenderBatch` composition.

use crate::audio_mixer::AudioMixerPanel;
use crate::calendar_media_popover::CalendarMediaPopover;
use crate::clipboard_history::ClipboardHistory;
use crate::control_center::ControlCenter;
use crate::dock::{Dock, DockClickOutcome};
use crate::launcher::plugins::PluginAction;
use crate::launcher::Launcher;
use crate::lockscreen::LockScreen;
use crate::network_popover::{ConnectivityTab, NetworkPopover};
use crate::notifications::NotificationCenter;
use crate::osd::{OsdKind, OsdOverlay};
use crate::power_menu::{PowerMenuCommand, PowerMenuOverlay};
use crate::surface_manager::{SurfaceManager, SurfaceRole};
use crate::switcher::{SwitcherScope, WindowSwitcher};
use crate::topbar::TopBar;
use crate::wallpaper::WallpaperSurface;
use furryties_ipc::compositor_types::DisplayOutput;
use furryties_ipc::protocol::{CompositorAction, Event, Request};
use furryties_ipc::types::SystemStatus;
use furryties_ui::layout::compute_layout;
use furryties_ui::renderer::pipeline::RenderBatch;
use std::collections::VecDeque;

/// Explicit service readiness state for `furryties-shell` UI diagnostics & fallbacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellServiceState {
    Loading,
    Ready,
    HardwareFallback(String),
    Error(String),
}

/// Outbound side-effect produced by shell interaction (IPC request or local spawn).
#[derive(Debug, Clone, PartialEq)]
pub enum ShellEffect {
    SendDaemonRequest(Request),
    SendCompositorRequest(Request),
    SpawnProcess(Vec<String>),
    CopyToClipboard(String),
}

/// Complete live state for the FurrytiesOS Liquid Glass desktop shell.
pub struct ShellState {
    pub service_state: ShellServiceState,
    pub status: SystemStatus,
    pub surfaces: SurfaceManager,
    pub wallpaper: WallpaperSurface,
    pub topbar: TopBar,
    pub dock: Dock,
    pub control_center: ControlCenter,
    pub launcher: Launcher,
    pub notifications: NotificationCenter,
    pub osd: OsdOverlay,
    pub switcher: WindowSwitcher,
    pub lockscreen: LockScreen,
    pub audio_mixer: AudioMixerPanel,
    pub calendar_media: CalendarMediaPopover,
    pub network_popover: NetworkPopover,
    pub clipboard_history: ClipboardHistory,
    pub power_menu: PowerMenuOverlay,
    pub pending_effects: VecDeque<ShellEffect>,
    pub frame_count: u64,
}

impl ShellState {
    pub fn new(output_name: impl Into<String>, width: f32, height: f32, scale: f32) -> Self {
        Self {
            service_state: ShellServiceState::Loading,
            status: SystemStatus::default(),
            surfaces: SurfaceManager::new(output_name, width, height, scale),
            wallpaper: WallpaperSurface::new(),
            topbar: TopBar::new(),
            dock: Dock::new(),
            control_center: ControlCenter::new(),
            launcher: Launcher::new(),
            notifications: NotificationCenter::new(),
            osd: OsdOverlay::new(),
            switcher: WindowSwitcher::new(),
            lockscreen: LockScreen::new(),
            audio_mixer: AudioMixerPanel::new(),
            calendar_media: CalendarMediaPopover::default(),
            network_popover: NetworkPopover::new(),
            clipboard_history: ClipboardHistory::default(),
            power_menu: PowerMenuOverlay::new(),
            pending_effects: VecDeque::new(),
            frame_count: 0,
        }
    }

    pub fn apply_initial_status(&mut self, status: SystemStatus) {
        self.status = status;
        self.service_state = ShellServiceState::Ready;
        self.topbar.push_metrics(&self.status);
        self.dock.sync_workspaces(&self.status.workspaces);
        self.audio_mixer.sync_daemon_audio(&self.status.audio);
        self.network_popover.sync_network(&self.status.network);
        self.network_popover.sync_bluetooth(&self.status.bluetooth);
        self.power_menu.active_profile = self.status.profile;
        if let Some(wp) = self.status.theme.wallpaper.clone() {
            self.wallpaper.transition_to(wp);
        } else {
            self.wallpaper.load_default_wallpaper();
        }
    }

    /// Synchronizes shell layer-surface geometry to the focused/primary compositor output.
    pub fn apply_outputs(&mut self, outputs: &[DisplayOutput]) {
        let primary = outputs
            .iter()
            .find(|o| o.focused)
            .or_else(|| outputs.first());
        if let Some(out) = primary {
            self.surfaces.output_name = out.name.clone();
            self.surfaces.resize_output(
                out.width as f32,
                out.height as f32,
                out.scale,
            );
            self.surfaces.rebuild_layout(
                self.dock.rendered_width,
                self.control_center.visible,
                self.launcher.visible,
                self.notifications.drawer.open,
                !self.notifications.toasts.toasts.is_empty(),
                self.osd.is_visible(),
                self.switcher.visible,
                self.lockscreen.locked,
            );
        }
    }

    pub fn mark_hardware_fallback(&mut self, reason: impl Into<String>) {
        self.service_state = ShellServiceState::HardwareFallback(reason.into());
    }

    pub fn mark_error(&mut self, err: impl Into<String>) {
        self.service_state = ShellServiceState::Error(err.into());
    }

    /// Processes a broadcast [`Event`] from `furrytiesd` or `furryties-compositor`.
    pub fn handle_ipc_event(&mut self, ev: Event) {
        match ev {
            Event::MetricsTick(m) => {
                self.status.metrics = m;
                self.topbar.push_metrics(&self.status);
            }
            Event::ThemeUpdated(t) => {
                if let Some(wp) = t.wallpaper.clone() {
                    if self.wallpaper.current.as_ref() != Some(&wp) {
                        self.wallpaper.transition_to(wp);
                    }
                }
                self.status.theme = *t;
            }
            Event::GlassParamsUpdated(g) => {
                self.status.theme.glass = g;
            }
            Event::KeymapChanged(spec) => {
                self.osd.trigger(OsdKind::Keymap {
                    layout: spec.layout,
                    variant: spec.variant,
                });
            }
            Event::WorkspacesChanged(ws) => {
                if let Some(focused) = ws
                    .iter()
                    .flat_map(|w| w.windows.iter())
                    .find(|w| w.focused)
                {
                    self.switcher.record_focus(focused.id);
                }
                self.status.workspaces = ws;
                self.topbar.workspaces.sync(&self.status.workspaces);
                self.dock.sync_workspaces(&self.status.workspaces);
            }
            Event::NotificationAdded(n) => {
                self.notifications.push(n);
                self.topbar.unread_notifications = self.notifications.unread_count();
            }
            Event::NotificationDismissed(id) => {
                self.notifications.dismiss(id);
                self.topbar.unread_notifications = self.notifications.unread_count();
            }
            Event::ProfileChanged(p) => {
                self.status.profile = p;
                self.power_menu.active_profile = p;
                self.osd.trigger(OsdKind::PerformanceProfile(p));
            }
            Event::AudioChanged(a) => {
                let changed = (a.sink_volume - self.status.audio.sink_volume).abs() > 0.005
                    || a.sink_muted != self.status.audio.sink_muted;
                self.status.audio = a.clone();
                self.audio_mixer.sync_daemon_audio(&self.status.audio);
                if changed {
                    self.osd.trigger(OsdKind::Volume {
                        level: a.sink_volume,
                        muted: a.sink_muted,
                    });
                }
            }
            Event::NetworkChanged(n) => {
                self.status.network = n;
                self.network_popover.sync_network(&self.status.network);
                self.control_center.wifi.scanning = false;
            }
            Event::BluetoothChanged(b) => {
                self.status.bluetooth = b;
                self.network_popover.sync_bluetooth(&self.status.bluetooth);
                self.control_center.bluetooth.busy_address = None;
            }
            Event::BrightnessChanged(b) => {
                self.status.brightness = b;
                self.osd.trigger(OsdKind::Brightness { level: b });
            }
            Event::WallpaperChanged(p) => {
                self.wallpaper.transition_to(p);
            }
            Event::OutputsChanged(outputs) => {
                self.apply_outputs(&outputs);
            }
            Event::ThermalUpdated(_)
            | Event::DiskUpdated(_)
            | Event::BatteryUpdated(_)
            | Event::SettingsChanged(_)
            | Event::PackagesChanged(_)
            | Event::AiStreamChunk(_)
            | Event::CodeDiagnosticsUpdated(_) => {}
        }
    }

    /// Toggles the Control Center drawer, closing mutually exclusive overlays.
    pub fn toggle_control_center(&mut self) {
        let open = !self.control_center.visible;
        if open {
            self.launcher.close();
            self.notifications.drawer.close();
            self.switcher.cancel();
        }
        self.control_center.set_visible(open);
    }

    /// Toggles the `Super+Space` launcher, closing mutually exclusive overlays.
    pub fn toggle_launcher(&mut self) {
        if self.launcher.visible {
            self.launcher.close();
        } else {
            self.control_center.set_visible(false);
            self.notifications.drawer.close();
            self.switcher.cancel();
            self.launcher.open();
        }
    }

    /// Toggles the notification history drawer.
    pub fn toggle_notification_drawer(&mut self) {
        let open = !self.notifications.drawer.open;
        if open {
            self.control_center.set_visible(false);
            self.launcher.close();
            self.notifications.drawer.open();
        } else {
            self.notifications.drawer.close();
        }
        self.topbar.unread_notifications = self.notifications.unread_count();
    }

    /// Opens the Alt+Tab MRU window switcher.
    pub fn open_switcher(&mut self, scope: SwitcherScope) {
        self.control_center.set_visible(false);
        self.launcher.close();
        self.switcher.open(&self.status.workspaces, scope);
    }

    /// Commits the Alt+Tab selection and queues a compositor workspace switch if needed.
    pub fn commit_switcher(&mut self) {
        if let Some((_wid, ws_id)) = self.switcher.commit() {
            self.pending_effects
                .push_back(ShellEffect::SendCompositorRequest(
                    Request::CompositorCommand(CompositorAction::SwitchWorkspace { id: ws_id }),
                ));
        }
    }

    /// Engages the session lockscreen and dismisses all interactive desktop overlays.
    pub fn lock_session(&mut self) {
        self.control_center.set_visible(false);
        self.launcher.close();
        self.notifications.drawer.close();
        self.switcher.cancel();
        self.audio_mixer.visible = false;
        self.calendar_media.close();
        self.network_popover.close();
        self.clipboard_history.visible = false;
        self.power_menu.close();
        self.wallpaper.set_video_paused(true);
        self.lockscreen.lock();
    }

    /// Executes a widget `action_id` triggered from TopBar, Dock, or Control Center.
    pub fn handle_ui_action(&mut self, action_id: &str) {
        match action_id {
            "shell:toggle_control_center" => {
                self.toggle_control_center();
                return;
            }
            "shell:toggle_audio_mixer" => {
                self.audio_mixer.visible = !self.audio_mixer.visible;
                return;
            }
            "shell:toggle_calendar_media" => {
                if self.calendar_media.visible {
                    self.calendar_media.close();
                } else {
                    self.calendar_media.open();
                }
                return;
            }
            "shell:toggle_network_popover" => {
                if self.network_popover.visible {
                    self.network_popover.close();
                } else {
                    self.network_popover.open(ConnectivityTab::Wifi);
                }
                return;
            }
            "shell:toggle_clipboard_history" => {
                self.clipboard_history.visible = !self.clipboard_history.visible;
                return;
            }
            "shell:toggle_power_menu" => {
                if self.power_menu.visible {
                    self.power_menu.close();
                } else {
                    self.power_menu.open(self.status.profile);
                }
                return;
            }
            _ => {}
        }
        if let Some(ws_str) = action_id.strip_prefix("ws:") {
            if let Ok(id) = ws_str.parse::<u8>() {
                self.pending_effects
                    .push_back(ShellEffect::SendCompositorRequest(
                        Request::CompositorCommand(CompositorAction::SwitchWorkspace { id }),
                    ));
            }
            return;
        }
        if let Some(idx_str) = action_id.strip_prefix("dock:activate:") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let focused_id = self
                    .status
                    .workspaces
                    .iter()
                    .flat_map(|w| w.windows.iter())
                    .find(|w| w.focused)
                    .map(|w| w.id);
                if let Some(outcome) = self.dock.activate(idx, focused_id) {
                    match outcome {
                        DockClickOutcome::Launch(argv) => {
                            self.pending_effects.push_back(ShellEffect::SpawnProcess(argv));
                        }
                        DockClickOutcome::FocusWindow(wid) => {
                            if let Some(ws_id) = self
                                .status
                                .workspaces
                                .iter()
                                .find(|ws| ws.windows.iter().any(|w| w.id == wid))
                                .map(|ws| ws.id)
                            {
                                self.pending_effects.push_back(ShellEffect::SendCompositorRequest(
                                    Request::CompositorCommand(CompositorAction::SwitchWorkspace {
                                        id: ws_id,
                                    }),
                                ));
                            }
                        }
                    }
                }
            }
            return;
        }
        if let Some(req) = self.control_center.dispatch_action(action_id, &self.status) {
            self.pending_effects
                .push_back(ShellEffect::SendDaemonRequest(req));
        }
    }

    /// Executes the currently selected launcher row and enqueues any resulting side effects.
    pub fn execute_launcher_selection(&mut self) {
        let Some(action) = self.launcher.activate_selected(&self.status.workspaces) else {
            return;
        };
        match action {
            PluginAction::SwitchProfile(p) => {
                self.pending_effects
                    .push_back(ShellEffect::SendDaemonRequest(Request::SetProfile(p)));
            }
            PluginAction::LockSession => self.lock_session(),
            PluginAction::ToggleDarkMode => {
                let req = Request::ApplyTheme {
                    wallpaper: self.status.theme.wallpaper.clone(),
                    seed_hex: Some(self.status.theme.seed_hex.clone()),
                    dark_mode: !self.status.theme.dark_mode,
                };
                self.pending_effects
                    .push_back(ShellEffect::SendDaemonRequest(req));
            }
            PluginAction::ToggleControlCenter => self.toggle_control_center(),
            PluginAction::FocusWindow { workspace_id, .. } => {
                self.pending_effects
                    .push_back(ShellEffect::SendCompositorRequest(
                        Request::CompositorCommand(CompositorAction::SwitchWorkspace {
                            id: workspace_id,
                        }),
                    ));
            }
            PluginAction::CopyText(text) => {
                self.clipboard_history
                    .push_text(text.clone(), "furryties-launcher");
                self.pending_effects
                    .push_back(ShellEffect::CopyToClipboard(text));
            }
            PluginAction::OpenPath(path) => {
                self.pending_effects
                    .push_back(ShellEffect::SpawnProcess(vec!["furryties-files".into(), path]));
            }
            PluginAction::SpawnApp(exec) => {
                let argv: Vec<String> = exec.split_whitespace().map(ToString::to_string).collect();
                if !argv.is_empty() {
                    self.pending_effects
                        .push_back(ShellEffect::SpawnProcess(argv));
                }
            }
        }
    }

    pub fn drain_effects(&mut self) -> Vec<ShellEffect> {
        self.pending_effects.drain(..).collect()
    }

    /// Steps all animations, recomputes layer-shell surface rectangles, and emits
    /// all visible shell surfaces into `batch`.
    pub fn step_and_render(&mut self, dt: f32, batch: &mut RenderBatch) {
        self.frame_count += 1;
        self.lockscreen.step(dt);
        self.wallpaper.set_video_paused(self.lockscreen.locked);
        self.wallpaper.step(dt);
        self.topbar.step(dt);
        self.dock.step_for_viewport(self.surfaces.output_width, dt);
        self.control_center.step(dt);
        self.notifications.step(dt);
        self.calendar_media.step(dt);
        self.osd.step(dt);
        if let Some(cmd) = self.power_menu.step(dt) {
            match cmd {
                PowerMenuCommand::CompositorRequest(req) => {
                    self.pending_effects
                        .push_back(ShellEffect::SendCompositorRequest(req));
                }
                PowerMenuCommand::DaemonRequest(req) => {
                    self.pending_effects
                        .push_back(ShellEffect::SendDaemonRequest(req));
                }
                PowerMenuCommand::RunCommand(argv) => {
                    self.pending_effects
                        .push_back(ShellEffect::SpawnProcess(argv));
                }
            }
        }
        self.topbar.dnd_active = self.notifications.dnd_enabled;
        self.topbar.unread_notifications = self.notifications.unread_count();

        self.surfaces.rebuild_layout(
            self.dock.rendered_width,
            self.control_center.visible,
            self.launcher.visible,
            self.notifications.drawer.open,
            !self.notifications.toasts.toasts.is_empty(),
            self.osd.is_visible(),
            self.switcher.visible,
            self.lockscreen.locked,
        );

        batch.clear();
        let theme = &self.status.theme;

        if self.lockscreen.locked {
            if let (Some(tree), Some(surf)) = (
                self.lockscreen.build_tree(&self.status, theme),
                self.surfaces.surface(SurfaceRole::LockScreen),
            ) {
                let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
                batch.emit_tree(&tree, &layout, theme);
            }
            return;
        }

        if let Some(surf) = self.surfaces.surface(SurfaceRole::TopBar) {
            let bar_tree = self.topbar.build_tree(&self.status, theme);
            let bar_layout = compute_layout(&bar_tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&bar_tree, &bar_layout, theme);
        }

        if let Some(surf) = self.surfaces.surface(SurfaceRole::Dock) {
            let dock_tree = self.dock.build_tree(theme);
            let dock_layout = compute_layout(&dock_tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&dock_tree, &dock_layout, theme);
        }

        if let (Some(tree), Some(surf)) = (
            self.notifications.toasts.build_tree(theme),
            self.surfaces.surface(SurfaceRole::ToastStack),
        ) {
            let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&tree, &layout, theme);
        }

        if self.control_center.visible {
            if let Some(surf) = self.surfaces.surface(SurfaceRole::ControlCenter) {
                let cc_tree = self.control_center.build_tree(&self.status, theme);
                let cc_layout = compute_layout(&cc_tree.to_layout_node(), surf.bounds);
                batch.emit_tree(&cc_tree, &cc_layout, theme);
            }
        }

        if let (Some(tree), Some(surf)) = (
            self.notifications.drawer.build_tree(theme),
            self.surfaces.surface(SurfaceRole::NotificationDrawer),
        ) {
            let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&tree, &layout, theme);
        }

        if let (Some(tree), Some(surf)) = (
            self.launcher.build_tree(&self.status.workspaces, theme),
            self.surfaces.surface(SurfaceRole::Launcher),
        ) {
            let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&tree, &layout, theme);
        }

        if let (Some(tree), Some(surf)) = (
            self.switcher.build_tree(theme),
            self.surfaces.surface(SurfaceRole::WindowSwitcher),
        ) {
            let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&tree, &layout, theme);
        }

        if let (Some(tree), Some(surf)) = (
            self.osd.build_tree(theme),
            self.surfaces.surface(SurfaceRole::Osd),
        ) {
            let layout = compute_layout(&tree.to_layout_node(), surf.bounds);
            batch.emit_tree(&tree, &layout, theme);
        }
    }
}
