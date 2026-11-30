//! Real-time Liquid Glass shader uniform editor for `furryties-settings`.
//!
//! Provides sliders for Dual-Kawase blur radius, refraction IOR strength,
//! chromatic aberration dispersion, Fresnel rim power, tint opacity, and corner
//! radius, alongside curated presets (`Liquid Clear`, `Frosted Ice`, `Obsidian Glass`),
//! undo history, and immediate `furryties-ipc` [`Request::SetGlassParams`] emission.

use furryties_ipc::app_types::GlassParamsUpdate;
use furryties_ipc::protocol::Request;
use furryties_ipc::types::LiquidGlassUniforms;
use serde::{Deserialize, Serialize};

/// Curated Liquid Glass shader presets available in the Shader Tuner UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassPresetProfile {
    LiquidClear,
    FrostedIce,
    ObsidianGlass,
}

impl GlassPresetProfile {
    pub const ALL: [Self; 3] = [Self::LiquidClear, Self::FrostedIce, Self::ObsidianGlass];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiquidClear => "Liquid Clear",
            Self::FrostedIce => "Frosted Ice",
            Self::ObsidianGlass => "Obsidian Glass",
        }
    }

    pub fn uniforms(self) -> GlassShaderUniforms {
        match self {
            Self::LiquidClear => GlassShaderUniforms {
                blur_radius: 12.0,
                refraction_strength: 1.52,
                chromatic_aberration: 0.0045,
                fresnel_power: 0.34,
                tint_opacity: 0.42,
                corner_radius: 18.0,
            },
            Self::FrostedIce => GlassShaderUniforms {
                blur_radius: 28.0,
                refraction_strength: 1.44,
                chromatic_aberration: 0.0020,
                fresnel_power: 0.28,
                tint_opacity: 0.62,
                corner_radius: 16.0,
            },
            Self::ObsidianGlass => GlassShaderUniforms {
                blur_radius: 20.0,
                refraction_strength: 1.38,
                chromatic_aberration: 0.0012,
                fresnel_power: 0.20,
                tint_opacity: 0.84,
                corner_radius: 14.0,
            },
        }
    }
}

/// Physical Liquid Glass shader slider parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GlassShaderUniforms {
    /// Dual-Kawase blur radius in logical pixels (`0.0..=64.0`).
    pub blur_radius: f32,
    /// Index-of-refraction curvature strength (`1.0..=2.2`).
    pub refraction_strength: f32,
    /// RGB dispersion offset (`0.0..=0.03`).
    pub chromatic_aberration: f32,
    /// Fresnel specular rim highlight intensity (`0.0..=1.0`).
    pub fresnel_power: f32,
    /// Background tint alpha (`0.15..=0.95`).
    pub tint_opacity: f32,
    /// Rounded-rectangle SDF corner radius (`0.0..=48.0`).
    pub corner_radius: f32,
}

impl Default for GlassShaderUniforms {
    fn default() -> Self {
        GlassPresetProfile::FrostedIce.uniforms()
    }
}

impl GlassShaderUniforms {
    /// Clamps all shader fields into physically valid GPU bounds.
    pub fn clamped(self) -> Self {
        Self {
            blur_radius: self.blur_radius.clamp(0.0, 64.0),
            refraction_strength: self.refraction_strength.clamp(1.0, 2.2),
            chromatic_aberration: self.chromatic_aberration.clamp(0.0, 0.03),
            fresnel_power: self.fresnel_power.clamp(0.0, 1.0),
            tint_opacity: self.tint_opacity.clamp(0.15, 0.95),
            corner_radius: self.corner_radius.clamp(0.0, 48.0),
        }
    }

    pub fn from_ipc_uniforms(u: &LiquidGlassUniforms) -> Self {
        Self {
            blur_radius: u.blur_radius,
            refraction_strength: u.refraction_ior,
            chromatic_aberration: u.chromatic_offset,
            fresnel_power: u.specular_rim_rgba[3],
            tint_opacity: u.tint_rgba[3],
            corner_radius: u.corner_radius,
        }
        .clamped()
    }

    pub fn to_ipc_patch(self) -> GlassParamsUpdate {
        let c = self.clamped();
        GlassParamsUpdate {
            blur_radius: Some(c.blur_radius),
            refraction_ior: Some(c.refraction_strength),
            chromatic_offset: Some(c.chromatic_aberration),
            tint_alpha: Some(c.tint_opacity),
            corner_radius: Some(c.corner_radius),
            rim_intensity: Some(c.fresnel_power),
            noise_grain: None,
        }
    }

    pub fn to_ipc_request(self) -> Request {
        Request::SetGlassParams(self.to_ipc_patch())
    }
}

/// Interactive slider parameter selector for live updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSliderField {
    BlurRadius,
    RefractionStrength,
    ChromaticAberration,
    FresnelPower,
    TintOpacity,
    CornerRadius,
}

/// Stateful live shader tuner with preset selection and undo stack.
#[derive(Debug, Clone)]
pub struct ShaderTuner {
    pub current: GlassShaderUniforms,
    pub active_preset: Option<GlassPresetProfile>,
    undo_stack: Vec<GlassShaderUniforms>,
}

impl Default for ShaderTuner {
    fn default() -> Self {
        Self::new(GlassPresetProfile::FrostedIce)
    }
}

impl ShaderTuner {
    pub fn new(initial: GlassPresetProfile) -> Self {
        Self {
            current: initial.uniforms(),
            active_preset: Some(initial),
            undo_stack: Vec::new(),
        }
    }

    /// Applies one of the curated Liquid Glass presets and returns the live IPC request.
    pub fn apply_preset(&mut self, preset: GlassPresetProfile) -> Request {
        self.push_undo();
        self.current = preset.uniforms();
        self.active_preset = Some(preset);
        self.current.to_ipc_request()
    }

    /// Updates a single slider parameter, clears the named preset badge, and returns the IPC request.
    pub fn set_slider(&mut self, field: GlassSliderField, value: f32) -> Request {
        self.push_undo();
        match field {
            GlassSliderField::BlurRadius => self.current.blur_radius = value,
            GlassSliderField::RefractionStrength => self.current.refraction_strength = value,
            GlassSliderField::ChromaticAberration => self.current.chromatic_aberration = value,
            GlassSliderField::FresnelPower => self.current.fresnel_power = value,
            GlassSliderField::TintOpacity => self.current.tint_opacity = value,
            GlassSliderField::CornerRadius => self.current.corner_radius = value,
        }
        self.current = self.current.clamped();
        self.active_preset = None;
        self.current.to_ipc_request()
    }

    /// Reverts to the previous uniform snapshot if available and emits the restoring IPC request.
    pub fn undo(&mut self) -> Option<Request> {
        let prev = self.undo_stack.pop()?;
        self.current = prev;
        self.active_preset = GlassPresetProfile::ALL
            .into_iter()
            .find(|p| p.uniforms() == self.current);
        Some(self.current.to_ipc_request())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 32 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_clamping_undo_and_ipc_patch_work() {
        let mut tuner = ShaderTuner::new(GlassPresetProfile::LiquidClear);
        assert_eq!(tuner.active_preset, Some(GlassPresetProfile::LiquidClear));

        let req1 = tuner.apply_preset(GlassPresetProfile::ObsidianGlass);
        assert!(matches!(req1, Request::SetGlassParams(ref p) if p.tint_alpha == Some(0.84)));

        let req2 = tuner.set_slider(GlassSliderField::BlurRadius, 999.0);
        assert_eq!(tuner.current.blur_radius, 64.0);
        assert!(tuner.active_preset.is_none());
        assert!(matches!(req2, Request::SetGlassParams(ref p) if p.blur_radius == Some(64.0)));

        assert!(tuner.can_undo());
        let undo_req = tuner.undo().unwrap();
        assert_eq!(tuner.active_preset, Some(GlassPresetProfile::ObsidianGlass));
        assert!(matches!(undo_req, Request::SetGlassParams(ref p) if p.blur_radius == Some(20.0)));
    }
}
