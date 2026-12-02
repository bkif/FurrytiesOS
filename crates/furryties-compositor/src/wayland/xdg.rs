//! `xdg_shell` toplevel and popup window lifecycle manager.

use crate::apps::AppHandle;
use crate::drm_blitter::ShmPixelBuffer;
use crate::layout::tiling::AnimatedGeometry;
use furryties_ipc::types::WindowInfo;
use furryties_ui::math::Rect;

/// Tracked `xdg_toplevel` surface managed by the compositor.
#[derive(Debug, Clone)]
pub struct XdgWindow {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub workspace_id: u8,
    pub floating: bool,
    pub fullscreen: bool,
    pub geometry: AnimatedGeometry,
    pub buffer: Option<ShmPixelBuffer>,
    pub app: Option<AppHandle>,
}

impl XdgWindow {
    pub fn new(id: u64, app_id: String, title: String, workspace_id: u8, initial: Rect) -> Self {
        Self {
            id,
            app_id,
            title,
            workspace_id,
            floating: false,
            fullscreen: false,
            geometry: AnimatedGeometry::new(initial),
            buffer: None,
            app: None,
        }
    }

    pub fn to_window_info(&self, focused: bool) -> WindowInfo {
        let r = self.geometry.current();
        WindowInfo {
            id: self.id,
            app_id: self.app_id.clone(),
            title: self.title.clone(),
            workspace_id: self.workspace_id,
            focused,
            floating: self.floating,
            fullscreen: self.fullscreen,
            x: r.x.round() as i32,
            y: r.y.round() as i32,
            width: r.width.round() as u32,
            height: r.height.round() as u32,
        }
    }
}
