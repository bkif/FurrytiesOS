//! Background wallpaper decoding (`image` crate PNG/JPEG/WebP), aspect-fill (`cover`)
//! UV crop computation, GLSL ES 3.00 / WGSL textured shaders, and procedural gradient
//! fallback for both hardware GPU and `llvmpipe` software GL modes.

use std::path::{Path, PathBuf};
use tracing::{info, warn};

/// Fullscreen wallpaper quad vertex shader (OpenGL ES 3.00).
pub const WALLPAPER_VERT_SHADER: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;

out vec2 v_uv;

void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

/// Textured wallpaper fragment shader (OpenGL ES 3.00) with centered aspect-fill (`cover`)
/// UV remapping and graceful procedural gradient fallback when no texture is bound.
pub const WALLPAPER_FRAG_SHADER: &str = r#"#version 300 es
precision highp float;

uniform sampler2D u_wallpaper_tex;
uniform vec4 u_uv_rect;      // u0, v0, u1, v1 centered aspect-fill crop
uniform int u_has_texture;   // 1 = sample wallpaper texture, 0 = procedural fallback
uniform float u_dim_factor;  // ambient brightness scalar (default 1.0)
uniform vec3 u_fallback_top;
uniform vec3 u_fallback_bottom;

in vec2 v_uv;
out vec4 o_color;

void main() {
    if (u_has_texture != 0) {
        vec2 cover_uv = mix(u_uv_rect.xy, u_uv_rect.zw, v_uv);
        vec4 texel = texture(u_wallpaper_tex, cover_uv);
        o_color = vec4(texel.rgb * u_dim_factor, 1.0);
    } else {
        float t = clamp(v_uv.y * 0.85 + v_uv.x * 0.15, 0.0, 1.0);
        vec3 grad = mix(u_fallback_top, u_fallback_bottom, t);
        o_color = vec4(grad * u_dim_factor, 1.0);
    }
}
"#;

/// Textured wallpaper shader (WGSL for `wgpu` backend) with centered aspect-fill (`cover`)
/// UV mapping and procedural gradient fallback.
pub const WALLPAPER_WGSL: &str = r#"
struct WallpaperUniforms {
    uv_rect: vec4<f32>,
    fallback_top: vec4<f32>,
    fallback_bottom: vec4<f32>,
    has_texture: u32,
    dim_factor: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var<uniform> u_wp: WallpaperUniforms;
@group(0) @binding(1) var t_wallpaper: texture_2d<f32>;
@group(0) @binding(2) var s_wallpaper: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>) -> VsOut {
    var out: VsOut;
    out.pos = vec4<f32>(pos, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (u_wp.has_texture != 0u) {
        let cover_uv = mix(u_wp.uv_rect.xy, u_wp.uv_rect.zw, in.uv);
        let texel = textureSample(t_wallpaper, s_wallpaper, cover_uv);
        return vec4<f32>(texel.rgb * u_wp.dim_factor, 1.0);
    }
    let t = clamp(in.uv.y * 0.85 + in.uv.x * 0.15, 0.0, 1.0);
    let grad = mix(u_wp.fallback_top.rgb, u_wp.fallback_bottom.rgb, t);
    return vec4<f32>(grad * u_wp.dim_factor, 1.0);
}
"#;

/// Decoded RGBA8 wallpaper texture ready for OpenGL ES 3.0 (`glTexImage2D`) or `wgpu` upload.
#[derive(Debug, Clone)]
pub struct WallpaperTextureData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub source_path: Option<PathBuf>,
    pub is_procedural_fallback: bool,
}

impl WallpaperTextureData {
    /// Decodes a PNG, JPEG, or WebP wallpaper file into tightly-packed RGBA8 pixels.
    pub fn decode_from_path(path: &Path) -> Option<Self> {
        match image::open(path) {
            Ok(img) => {
                let rgba_img = img.to_rgba8();
                let (width, height) = rgba_img.dimensions();
                if width == 0 || height == 0 {
                    return None;
                }
                Some(Self {
                    width,
                    height,
                    rgba: rgba_img.into_raw(),
                    source_path: Some(path.to_path_buf()),
                    is_procedural_fallback: false,
                })
            }
            Err(err) => {
                warn!(path = %path.display(), error = %err, "failed to decode wallpaper image");
                None
            }
        }
    }

    /// Generates a lightweight procedural twilight-obsidian fallback texture when no
    /// image exists on disk.
    pub fn procedural_fallback() -> Self {
        let width = 64u32;
        let height = 36u32;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let ty = y as f32 / (height.saturating_sub(1).max(1)) as f32;
            for x in 0..width {
                let tx = x as f32 / (width.saturating_sub(1).max(1)) as f32;
                let t = (ty * 0.8 + tx * 0.2).clamp(0.0, 1.0);
                let r = (18.0 + t * 24.0) as u8;
                let g = (24.0 + t * 34.0) as u8;
                let b = (42.0 + t * 48.0) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Self {
            width,
            height,
            rgba,
            source_path: None,
            is_procedural_fallback: true,
        }
    }

    /// Loads `custom` if readable, else falls back to `/usr/share/backgrounds/furryties/default.jpg`
    /// (or configured `theme.toml` wallpaper), and finally to a procedural gradient if absent.
    pub fn load_with_fallback(custom: Option<&Path>) -> Self {
        if let Some(p) = custom {
            if let Some(decoded) = Self::decode_from_path(p) {
                info!(path = %p.display(), w = decoded.width, h = decoded.height, "loaded custom wallpaper texture");
                return decoded;
            }
            warn!(path = %p.display(), "custom wallpaper unreadable; falling back to default FurrytiesOS wallpaper");
        }

        if let Some(default_wp) = furryties_theme::resolve_default_wallpaper_path() {
            if let Some(decoded) = Self::decode_from_path(&default_wp) {
                info!(path = %default_wp.display(), w = decoded.width, h = decoded.height, "loaded default FurrytiesOS wallpaper texture");
                return decoded;
            }
        }

        info!("no wallpaper image found on disk; using procedural shader gradient fallback");
        Self::procedural_fallback()
    }

    /// Computes centered **aspect-fill (`cover`)** UV crop `[u0, v0, u1, v1]` for rendering
    /// on an output of `(output_w, output_h)` without distortion or stretching.
    pub fn compute_cover_uv(&self, output_w: u32, output_h: u32) -> [f32; 4] {
        compute_aspect_fill_uv(
            self.width as f32,
            self.height as f32,
            output_w.max(1) as f32,
            output_h.max(1) as f32,
        )
    }
}

/// Computes centered aspect-fill (`cover`) normalized UV crop `[u0, v0, u1, v1]`.
pub fn compute_aspect_fill_uv(img_w: f32, img_h: f32, out_w: f32, out_h: f32) -> [f32; 4] {
    let img_ar = img_w.max(1.0) / img_h.max(1.0);
    let out_ar = out_w.max(1.0) / out_h.max(1.0);

    if img_ar > out_ar {
        let visible_u = out_ar / img_ar;
        let pad = (1.0 - visible_u) * 0.5;
        [pad, 0.0, 1.0 - pad, 1.0]
    } else {
        let visible_v = img_ar / out_ar;
        let pad = (1.0 - visible_v) * 0.5;
        [0.0, pad, 1.0, 1.0 - pad]
    }
}

/// Compositor background wallpaper render pass rendered behind all Liquid Glass surfaces.
#[derive(Debug, Clone)]
pub struct WallpaperRenderPass {
    pub texture: WallpaperTextureData,
    pub output_width: u32,
    pub output_height: u32,
    pub uv_rect: [f32; 4],
    pub dim_factor: f32,
    pub vert_src: &'static str,
    pub frag_src: &'static str,
    pub wgsl_src: &'static str,
}

impl WallpaperRenderPass {
    pub fn new(output_w: u32, output_h: u32, custom_path: Option<&Path>) -> Self {
        let texture = WallpaperTextureData::load_with_fallback(custom_path);
        let uv_rect = texture.compute_cover_uv(output_w, output_h);
        Self {
            texture,
            output_width: output_w.max(1),
            output_height: output_h.max(1),
            uv_rect,
            dim_factor: 1.0,
            vert_src: WALLPAPER_VERT_SHADER,
            frag_src: WALLPAPER_FRAG_SHADER,
            wgsl_src: WALLPAPER_WGSL,
        }
    }

    /// Switches the active background wallpaper, falling back cleanly if unreadable.
    pub fn set_wallpaper(&mut self, path: &Path) -> bool {
        let loaded = WallpaperTextureData::load_with_fallback(Some(path));
        let ok = loaded.source_path.as_deref() == Some(path);
        self.uv_rect = loaded.compute_cover_uv(self.output_width, self.output_height);
        self.texture = loaded;
        ok
    }

    pub fn resize(&mut self, output_w: u32, output_h: u32) {
        self.output_width = output_w.max(1);
        self.output_height = output_h.max(1);
        self.uv_rect = self
            .texture
            .compute_cover_uv(self.output_width, self.output_height);
    }

    pub fn has_image_texture(&self) -> bool {
        !self.texture.is_procedural_fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_fill_cover_crops_without_stretching() {
        // Wider image on 16:9 display crops horizontally (u0..u1)
        let uv = compute_aspect_fill_uv(3840.0, 1080.0, 1920.0, 1080.0);
        assert!((uv[0] - 0.25).abs() < 1e-4);
        assert!((uv[2] - 0.75).abs() < 1e-4);
        assert_eq!(uv[1], 0.0);
        assert_eq!(uv[3], 1.0);

        // Taller image on 16:9 display crops vertically (v0..v1)
        let uv_tall = compute_aspect_fill_uv(1000.0, 1000.0, 2000.0, 1000.0);
        assert_eq!(uv_tall[0], 0.0);
        assert_eq!(uv_tall[2], 1.0);
        assert!((uv_tall[1] - 0.25).abs() < 1e-4);
        assert!((uv_tall[3] - 0.75).abs() < 1e-4);
    }

    #[test]
    fn missing_wallpaper_falls_back_gracefully() {
        let pass = WallpaperRenderPass::new(1920, 1080, Some(Path::new("/nonexistent/wallpaper.png")));
        assert!(pass.texture.width > 0 && pass.texture.height > 0);
        assert_eq!(
            pass.texture.rgba.len(),
            (pass.texture.width * pass.texture.height * 4) as usize
        );
    }
}
