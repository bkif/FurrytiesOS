//! Onyx OS Liquid Glass UI Engine.
//!
//! Provides math primitives, analytical damped harmonic spring physics,
//! a two-pass constraint-based Flexbox layout engine, retained reactive widgets
//! with explicit interactive states, `fontdue` glyph rasterization & atlas
//! packing, and OpenGL ES 3.0+ Dual-Kawase Liquid Glass shaders and batching.

pub mod input;
pub mod layout;
pub mod math;
pub mod physics;
pub mod renderer;
pub mod text;
pub mod widget;

use thiserror::Error;

/// Unified error type for `onyx-ui`.
#[derive(Debug, Error)]
pub enum UiError {
    #[error("font load error: {0}")]
    FontLoad(String),

    #[error("shader compilation error: {0}")]
    Shader(String),

    #[error("atlas capacity exceeded")]
    AtlasFull,
}

pub type Result<T> = std::result::Result<T, UiError>;
