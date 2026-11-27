//! Core `OnyxCompositorState` managing workspaces, windows, layer-shell surfaces,
//! XWayland, tiling layout, spring animations, and Liquid Glass theme uniforms.

use crate::backend::{BackendKind, OutputInfo};
use crate::input::keybinds::XkbConfig;
use crate::layout::tiling::{compute_tiling, LayoutMode};
use crate::render::glass_pass::GlassRenderPass;
use crate::wayland::layer_shell::{compute_work_area, LayerSurface};
use crate::wayland::xdg::XdgWindow;
use crate::wayland::xwayland::XWaylandBridge;
use onyx_ipc::protocol::CompositorAction;
use onyx_ipc::types::{ThemeTokens, WorkspaceSnapshot};
use onyx_ui::math::Rect;
use std::collections::HashMap;

/// Core compositor state.
pub struct OnyxCompositorState {
    pub backend: BackendKind,
    pub output: OutputInfo,
    pub xkb: XkbConfig,
    pub active_workspace: u8,
    pub workspace_layouts: HashMap<u8, LayoutMode>,
    pub windows: Vec<XdgWindow>,
    pub focused_window: Option<u64>,
    pub layer_surfaces: Vec<LayerSurface>,
    pub xwayland: XWaylandBridge,
    pub glass_pass: GlassRenderPass,
    pub theme: ThemeTokens,
    pub locked: bool,
    pub launcher_open: bool,
    pub control_center_open: bool,
    pub gap_px: f32,
    next_window_id: u64,
}

impl OnyxCompositorState {
    pub fn new(backend: BackendKind, output: OutputInfo) -> Self {
        let mut workspace_layouts = HashMap::new();
        for id in 1..=9 {
            workspace_layouts.insert(id, LayoutMode::Bsp);
        }
        let theme = ThemeTokens::default();
        let glass_pass = GlassRenderPass::new(output.width, output.height, theme.glass);

        Self {
            backend,
            output,
            xkb: XkbConfig::default(),
            active_workspace: 1,
            workspace_layouts,
            windows: Vec::new(),
            focused_window: None,
            layer_surfaces: Vec::new(),
            xwayland: XWaylandBridge::new(0),
            glass_pass,
            theme,
            locked: false,
            launcher_open: false,
            control_center_open: false,
            gap_px: 10.0,
            next_window_id: 1,
        }
    }

    /// Maps a new `xdg_toplevel` window onto the active workspace and retiles.
    pub fn map_window(&mut self, app_id: impl Into<String>, title: impl Into<String>) -> u64 {
        let id = self.next_window_id;
        self.next_window_id += 1;
        let work = self.work_area();
        let win = XdgWindow::new(id, app_id.into(), title.into(), self.active_workspace, work);
        self.windows.push(win);
        self.focused_window = Some(id);
        self.retile_workspace(self.active_workspace);
        id
    }

    /// Closes a window by ID and retiles its workspace.
    pub fn close_window(&mut self, id: u64) {
        let ws = self.windows.iter().find(|w| w.id == id).map(|w| w.workspace_id);
        self.windows.retain(|w| w.id != id);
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
    }

    pub fn work_area(&self) -> Rect {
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
            .unwrap_or(LayoutMode::Bsp);

        let tiled_ids: Vec<u64> = self
            .windows
            .iter()
            .filter(|w| w.workspace_id == workspace_id && !w.floating && !w.fullscreen)
            .map(|w| w.id)
            .collect();

        let rects = compute_tiling(mode, &tiled_ids, work, self.gap_px, 0.55);
        for win in &mut self.windows {
            if win.workspace_id != workspace_id {
                continue;
            }
            if win.fullscreen {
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
    }

    pub fn step_animations(&mut self, dt: f32) {
        for win in &mut self.windows {
            win.geometry.step(dt);
        }
    }

    pub fn update_theme(&mut self, theme: ThemeTokens) {
        self.glass_pass.update_uniforms(theme.glass);
        self.theme = theme;
    }

    pub fn apply_action(&mut self, action: CompositorAction) {
        match action {
            CompositorAction::SwitchWorkspace { id } if (1..=9).contains(&id) => {
                self.active_workspace = id;
                self.focused_window = self
                    .windows
                    .iter()
                    .rev()
                    .find(|w| w.workspace_id == id)
                    .map(|w| w.id);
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
                        self.retile_workspace(old);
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
                    if let Some(win) = self.windows.iter_mut().find(|w| w.id == id) {
                        win.floating = !win.floating;
                    }
                    self.retile_workspace(self.active_workspace);
                }
            }
            CompositorAction::CycleLayout => {
                let entry = self
                    .workspace_layouts
                    .entry(self.active_workspace)
                    .or_insert(LayoutMode::Bsp);
                *entry = entry.next();
                self.retile_workspace(self.active_workspace);
            }
            CompositorAction::FocusWindow { window_id } => {
                if let Some(win) = self.windows.iter().find(|w| w.id == window_id) {
                    self.active_workspace = win.workspace_id;
                    self.focused_window = Some(window_id);
                }
            }
            CompositorAction::LockSession => self.locked = true,
            CompositorAction::ToggleLauncher => self.launcher_open = !self.launcher_open,
            CompositorAction::ToggleControlCenter => {
                self.control_center_open = !self.control_center_open;
            }
            CompositorAction::ReloadConfig | CompositorAction::SwitchWorkspace { .. } | CompositorAction::MoveWindowToWorkspace { .. } => {}
        }
    }

    pub fn workspace_snapshots(&self) -> Vec<WorkspaceSnapshot> {
        (1..=9)
            .map(|id| {
                let layout = self
                    .workspace_layouts
                    .get(&id)
                    .copied()
                    .unwrap_or(LayoutMode::Bsp)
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tiles_and_switches_workspaces() {
        let mut st = OnyxCompositorState::new(BackendKind::Winit, OutputInfo::default());
        let w1 = st.map_window("onyx-term", "Terminal");
        let w2 = st.map_window("onyx-files", "Files");
        assert_eq!(st.focused_window, Some(w2));
        st.step_animations(1.0);
        st.apply_action(CompositorAction::MoveWindowToWorkspace {
            window_id: Some(w1),
            workspace_id: 2,
        });
        let snaps = st.workspace_snapshots();
        assert_eq!(snaps[0].windows.len(), 1);
        assert_eq!(snaps[1].windows.len(), 1);
    }
}
