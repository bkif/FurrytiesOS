//! Layered Z-ordered Wayland compositor scene graph compiling windows,
//! layer-shell panels, Liquid Glass borders, and session-lock shields into an
//! instanced `furryties_ui::renderer::batch::GpuDrawBatch`.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::{ColorRGBA, CornerRadii, Rect};
use furryties_ui::renderer::batch::GpuDrawBatch;

/// Strict compositor stacking layer matching `zwlr_layer_shell_v1` + `ext-session-lock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SceneLayer {
    Background = 0,
    Bottom = 1,
    TiledWindows = 2,
    FloatingWindows = 3,
    Top = 4,
    Fullscreen = 5,
    Overlay = 6,
    LockScreen = 7,
}

/// Visual surface kind inside the compositor scene graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceMaterial {
    Wallpaper,
    OpaqueClient,
    LiquidGlass,
    DimScrim,
}

/// Single renderable element in the compositor scene graph.
#[derive(Debug, Clone)]
pub struct SceneNode {
    pub id: u64,
    pub layer: SceneLayer,
    pub rect: Rect,
    pub corner_radius: f32,
    pub opacity: f32,
    pub focused: bool,
    pub material: SurfaceMaterial,
}

/// Frame statistics emitted after compiling a scene into GPU batches.
#[derive(Debug, Clone, Copy, Default)]
pub struct SceneBuildStats {
    pub total_nodes: usize,
    pub culled_nodes: usize,
    pub glass_panels: usize,
    pub quad_primitives: usize,
    pub wallpaper_visible: bool,
}

/// Layered compositor scene graph builder.
#[derive(Debug, Default)]
pub struct SceneGraph {
    nodes: Vec<SceneNode>,
}

impl SceneGraph {
    pub fn new() -> Self {
        Self {
            nodes: Vec::with_capacity(64),
        }
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    pub fn push(&mut self, node: SceneNode) {
        if node.opacity > 0.005 && node.rect.width > 0.0 && node.rect.height > 0.0 {
            self.nodes.push(node);
        }
    }

    /// Sorts all nodes back-to-front by `(SceneLayer, insertion_order)`, applies
    /// top-down opaque occlusion culling, and emits Liquid Glass + border draw instances.
    pub fn compile(
        &mut self,
        viewport: Rect,
        theme: &ThemeTokens,
        locked: bool,
    ) -> (GpuDrawBatch, SceneBuildStats) {
        self.nodes.sort_by_key(|n| n.layer);

        let mut batch = GpuDrawBatch::new(viewport);
        let mut stats = SceneBuildStats {
            total_nodes: self.nodes.len(),
            ..SceneBuildStats::default()
        };

        // When locked, strictly suppress all layers below LockScreen so no client pixels leak.
        let active_nodes: Vec<&SceneNode> = self
            .nodes
            .iter()
            .filter(|n| !locked || n.layer == SceneLayer::LockScreen)
            .collect();

        // Collect opaque occluders front-to-back to cull completely hidden surfaces.
        let mut occluders: Vec<Rect> = Vec::new();
        let mut visible_flags = vec![true; active_nodes.len()];
        for (rev_idx, node) in active_nodes.iter().enumerate().rev() {
            let fully_occluded = occluders.iter().any(|occ| {
                node.rect.x >= occ.x
                    && node.rect.y >= occ.y
                    && node.rect.x + node.rect.width <= occ.x + occ.width
                    && node.rect.y + node.rect.height <= occ.y + occ.height
            });
            if fully_occluded {
                visible_flags[rev_idx] = false;
                stats.culled_nodes += 1;
            } else if node.material == SurfaceMaterial::OpaqueClient
                && node.opacity >= 0.999
                && node.corner_radius <= 0.5
            {
                occluders.push(node.rect);
            }
        }

        let focus_border = ColorRGBA::from_hex(&theme.primary, 0.92);
        let unfocused_border = ColorRGBA::from_hex(&theme.outline, 0.35);

        for (idx, node) in active_nodes.iter().enumerate() {
            if !visible_flags[idx] {
                continue;
            }
            let z = (node.layer as u32 as f32) * 10.0 + (idx as f32) * 0.05;
            let radii = CornerRadii::uniform(node.corner_radius);

            match node.material {
                SurfaceMaterial::Wallpaper => {
                    // Rendered behind all Liquid Glass and client surfaces by `WallpaperRenderPass`;
                    // never overwrite it with a solid `surface_container` quad or hairline border.
                    stats.wallpaper_visible = true;
                }
                SurfaceMaterial::LiquidGlass => {
                    let mut u = theme.glass;
                    u.tint_rgba[3] *= node.opacity;
                    u.specular_rim_rgba[3] *= node.opacity;
                    batch.push_glass(node.rect, radii, u, z);
                    stats.glass_panels += 1;
                }
                SurfaceMaterial::OpaqueClient => {
                    let surface_bg = ColorRGBA::from_hex(&theme.surface_container, node.opacity);
                    batch.push_quad(node.rect, radii, surface_bg, 0.0, z);
                    stats.quad_primitives += 1;
                    // Focus / inactive hairline border
                    let border = if node.focused {
                        focus_border
                    } else {
                        unfocused_border
                    };
                    batch.push_quad(
                        node.rect,
                        radii,
                        border,
                        if node.focused { 2.0 } else { 1.0 },
                        z + 0.01,
                    );
                    stats.quad_primitives += 1;
                }
                SurfaceMaterial::DimScrim => {
                    batch.push_quad(
                        node.rect,
                        CornerRadii::ZERO,
                        ColorRGBA::new(0.0, 0.0, 0.0, 0.45 * node.opacity),
                        0.0,
                        z,
                    );
                    stats.quad_primitives += 1;
                }
            }
        }

        (batch, stats)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}
