//! Compatibility facade re-exporting Liquid Glass shader uniform helpers from [`crate::glass`].

pub use crate::glass::{
    compute_glass_uniforms, compute_glass_uniforms_with_preset, interpolate_glass_uniforms,
    ExtendedGlassUniforms, GlassMaterialProfile, GlassPreset,
};
