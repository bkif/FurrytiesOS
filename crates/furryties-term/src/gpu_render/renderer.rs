//! Instanced GPU draw-list compiler for `furryties-term`: transforms a [`TerminalGrid`]
//! into batched background quads, glyph quads, underline/strikethrough decorations,
//! selection/search highlights, and a spring-animated cursor.

use crate::ansi::sgr::{CellFlags, UnderlineStyle};
use crate::config::{CursorStyle, TerminalConfig};
use crate::gpu_render::atlas::{TermGlyphAtlas, TermGlyphKey};
use crate::gpu_render::shaders::{CELL_BG_WGSL, CURSOR_WGSL, DECORATION_WGSL, GLYPH_WGSL_SHADER};
use crate::grid::TerminalGrid;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::{ColorRGBA, Rect, Vec2};
use furryties_ui::physics::{Spring2D, SpringConfig};

/// Background rectangle instance submitted to `CELL_BG_WGSL`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellBgInstance {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
}

/// Glyph quad instance submitted to `GLYPH_WGSL_SHADER`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphQuadInstance {
    pub pos: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub fg: [f32; 4],
    pub bg: [f32; 4],
}

/// Underline or strikethrough decoration instance submitted to `DECORATION_WGSL`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecorationInstance {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub kind: u32,
}

/// Animated cursor quad submitted to `CURSOR_WGSL`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorQuad {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub visible: bool,
}

/// Complete compiled frame draw batch for a single terminal pane.
#[derive(Debug, Default)]
pub struct TermFrameBatch {
    pub bg_instances: Vec<CellBgInstance>,
    pub glyph_instances: Vec<GlyphQuadInstance>,
    pub decorations: Vec<DecorationInstance>,
    pub cursor: Option<CursorQuad>,
}

/// GPU terminal renderer state with spring-animated cursor, glyph atlas, and live theme sync.
pub struct TermGpuRenderer {
    pub cursor_spring: Spring2D,
    pub theme: ThemeTokens,
    pub atlas: TermGlyphAtlas,
    pub shader_wgsl: &'static str,
    pub bg_shader_wgsl: &'static str,
    pub deco_shader_wgsl: &'static str,
    pub cursor_shader_wgsl: &'static str,
    blink_elapsed_secs: f32,
    pub cursor_blink_on: bool,
}

impl TermGpuRenderer {
    pub fn new(theme: ThemeTokens) -> Self {
        Self {
            cursor_spring: Spring2D::new(Vec2::ZERO, SpringConfig::SNAPPY),
            theme,
            atlas: TermGlyphAtlas::default(),
            shader_wgsl: GLYPH_WGSL_SHADER,
            bg_shader_wgsl: CELL_BG_WGSL,
            deco_shader_wgsl: DECORATION_WGSL,
            cursor_shader_wgsl: CURSOR_WGSL,
            blink_elapsed_secs: 0.0,
            cursor_blink_on: true,
        }
    }

    pub fn sync_theme(&mut self, theme: ThemeTokens) {
        self.theme = theme;
    }

    pub fn update_cursor(
        &mut self,
        col: usize,
        row: usize,
        cell_w: f32,
        cell_h: f32,
        dt: f32,
    ) -> Vec2 {
        self.cursor_spring
            .set_target(Vec2::new(col as f32 * cell_w, row as f32 * cell_h));
        self.cursor_spring.step(dt)
    }

    /// Compiles `grid` inside pixel `pane_rect` into instanced GPU draw lists.
    pub fn build_frame(
        &mut self,
        grid: &TerminalGrid,
        pane_rect: Rect,
        config: &TerminalConfig,
        dt: f32,
        focused: bool,
    ) -> TermFrameBatch {
        self.atlas.begin_frame();
        self.blink_elapsed_secs += dt;
        let blink_period = (config.cursor_blink_ms as f32 / 1000.0).max(0.15);
        if self.blink_elapsed_secs >= blink_period {
            self.blink_elapsed_secs %= blink_period;
            self.cursor_blink_on = !self.cursor_blink_on;
        }

        let (cell_w, cell_h) = config.cell_metrics();
        let pad = config.padding_px;
        let origin_x = pane_rect.x + pad;
        let origin_y = pane_rect.y + pad;
        let font_px = config.font_size_px.round() as u16;

        let default_bg = rgb_to_f4(grid.palette.default_bg, config.glass_opacity);
        let sel_bg = ColorRGBA::from_hex(&self.theme.primary_container, 0.72).to_array();
        let search_bg = ColorRGBA::from_hex(&self.theme.tertiary, 0.55).to_array();
        let search_focus_bg = ColorRGBA::from_hex(&self.theme.primary, 0.85).to_array();

        let mut batch = TermFrameBatch::default();

        // Pane glass backdrop quad
        batch.bg_instances.push(CellBgInstance {
            pos: [pane_rect.x, pane_rect.y],
            size: [pane_rect.width, pane_rect.height],
            color: default_bg,
        });

        let visible = grid.visible_rows();
        for (vis_row, (abs_line, row)) in visible.iter().enumerate() {
            let y = origin_y + vis_row as f32 * cell_h;
            for (col, cell) in row.cells.iter().enumerate() {
                let x = origin_x + col as f32 * cell_w;

                let is_selected = grid
                    .selection
                    .map_or(false, |s| s.contains(*abs_line, col));

                let search_hit = grid.search.matches.iter().enumerate().find(|(_, m)| {
                    m.abs_line == *abs_line && col >= m.start_col && col < m.end_col
                });

                let mut fg = cell.fg;
                let mut bg = cell.bg;
                if cell.flags.contains(CellFlags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }

                let mut fg_f4 = rgb_to_f4(fg, if cell.flags.contains(CellFlags::DIM) { 0.62 } else { 1.0 });
                if cell.flags.contains(CellFlags::HIDDEN) {
                    fg_f4[3] = 0.0;
                }

                let bg_f4 = if let Some((m_idx, _)) = search_hit {
                    if m_idx == grid.search.focused_match {
                        search_focus_bg
                    } else {
                        search_bg
                    }
                } else if is_selected {
                    sel_bg
                } else {
                    rgb_to_f4(bg, 1.0)
                };

                if is_selected || search_hit.is_some() || bg != grid.palette.default_bg {
                    batch.bg_instances.push(CellBgInstance {
                        pos: [x, y],
                        size: [cell_w, cell_h],
                        color: bg_f4,
                    });
                }

                if cell.ch != ' ' && !cell.flags.contains(CellFlags::WIDE_SPACER) {
                    let key = TermGlyphKey {
                        ch: cell.ch,
                        bold: cell.bold(),
                        italic: cell.italic(),
                        font_px,
                    };
                    let uv = self.atlas.get_or_insert(key, cell_w as u32, cell_h as u32);
                    batch.glyph_instances.push(GlyphQuadInstance {
                        pos: [x, y],
                        uv_min: uv.uv_min,
                        uv_max: uv.uv_max,
                        fg: fg_f4,
                        bg: [0.0, 0.0, 0.0, 0.0],
                    });
                }

                if cell.underline != UnderlineStyle::None || cell.hyperlink_id != 0 {
                    let deco_kind = match cell.underline {
                        UnderlineStyle::Straight => 1,
                        UnderlineStyle::Double => 2,
                        UnderlineStyle::Curly => 3,
                        UnderlineStyle::Dotted => 4,
                        UnderlineStyle::Dashed => 5,
                        UnderlineStyle::None => 1,
                    };
                    let u_col = cell
                        .underline_rgb
                        .map(|rgb| rgb_to_f4(rgb, 1.0))
                        .unwrap_or(fg_f4);
                    batch.decorations.push(DecorationInstance {
                        pos: [x, y + cell_h - 3.0],
                        size: [cell_w, 3.0],
                        color: u_col,
                        kind: deco_kind,
                    });
                }

                if cell.flags.contains(CellFlags::STRIKETHROUGH) {
                    batch.decorations.push(DecorationInstance {
                        pos: [x, y + cell_h * 0.5],
                        size: [cell_w, 1.5],
                        color: fg_f4,
                        kind: 6,
                    });
                }
            }
        }

        // Animated cursor (only when pinned to live bottom and cursor visible)
        if grid.modes.cursor_visible && grid.scrollback.viewport_offset == 0 {
            let rel = self.update_cursor(grid.cursor_col, grid.cursor_row, cell_w, cell_h, dt);
            let cx = origin_x + rel.x;
            let cy = origin_y + rel.y;
            let (cpos, csize, radius) = match grid.cursor_style {
                CursorStyle::Block => ([cx, cy], [cell_w, cell_h], 2.0),
                CursorStyle::Beam => ([cx, cy + 1.0], [2.5, cell_h - 2.0], 1.25),
                CursorStyle::Underline => ([cx, cy + cell_h - 2.5], [cell_w, 2.5], 1.0),
            };
            let blink_vis = !grid.modes.cursor_blink || !focused || self.cursor_blink_on;
            batch.cursor = Some(CursorQuad {
                pos: cpos,
                size: csize,
                color: rgb_to_f4(grid.palette.cursor_color, if focused { 0.92 } else { 0.45 }),
                corner_radius: radius,
                visible: blink_vis,
            });
        }

        batch
    }
}

fn rgb_to_f4(rgb: [u8; 3], a: f32) -> [f32; 4] {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        a,
    ]
}
