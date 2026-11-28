//! Onyx OS Liquid Glass UI Engine.
//!
//! Provides 2D affine geometry & rounded-rect SDF math, OKLab perceptual color
//! blending, analytical damped harmonic springs & cubic-bezier easing, two-pass
//! constraint-based Flexbox layout, Z-index SDF hit-testing & focus-trap input,
//! word-wrapping text shaping & `fontdue` glyph atlas packing, Dual-Kawase blur
//! & Liquid Glass GLSL shaders with `bytemuck` instanced batching, and stateful
//! interactive widgets.

pub mod color;
pub mod easing;
pub mod flex_engine;
pub mod geometry;
pub mod input;
pub mod input_system;
pub mod layout;
pub mod math;
pub mod physics;
pub mod renderer;
pub mod text;
pub mod text_engine;
pub mod widget;
pub mod widgets;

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
