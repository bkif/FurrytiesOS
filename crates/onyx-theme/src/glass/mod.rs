//! Liquid Glass optical shader uniform synthesis and material presets.

pub mod presets;
pub mod uniforms;

pub use presets::{GlassMaterialProfile, GlassPreset};
pub use uniforms::{
    compute_glass_uniforms, compute_glass_uniforms_with_preset, interpolate_glass_uniforms,
    ExtendedGlassUniforms,
};
