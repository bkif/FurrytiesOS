//! GPU rendering pipeline for `furryties-term`: WGSL shaders, shelf-packed glyph UV
//! atlas, and instanced draw-batch compiler.

pub mod atlas;
pub mod renderer;
pub mod shaders;

pub use renderer::{
    CellBgInstance, CursorQuad, DecorationInstance, GlyphQuadInstance, TermFrameBatch,
    TermGpuRenderer,
};
pub use shaders::{CELL_BG_WGSL, CURSOR_WGSL, DECORATION_WGSL, GLYPH_WGSL_SHADER};
