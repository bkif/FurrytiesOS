//! Multi-output Liquid Glass wallpaper surface controller with spring cross-fade,
//! fit-mode UV calculation, time-of-day ambient tinting, slideshow rotation,
//! and Material You 3 palette extraction hooks.

use furryties_ui::math::{ColorRGBA, Rect};
use furryties_ui::physics::{Spring1D, SpringConfig};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Wallpaper scaling mode when image aspect ratio differs from monitor aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WallpaperFit {
    #[default]
    Fill,
    Fit,
    Center,
    Stretch,
}

/// Normalized UV crop rectangle computed for a wallpaper image on a target output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallpaperUvCrop {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub dst: Rect,
}

/// Manages active and previous wallpaper paths (both looping video and static images)
/// with spring-driven cross-fade, poster frame-0 decoding, and slideshow support.
#[derive(Debug, Clone)]
pub struct WallpaperSurface {
    pub current: Option<PathBuf>,
    pub previous: Option<PathBuf>,
    pub decoded: Option<DecodedWallpaperTexture>,
    pub poster_path: Option<PathBuf>,
    pub is_video: bool,
    pub video_paused: bool,
    pub procedural_fallback: bool,
    pub fit: WallpaperFit,
    pub fade: Spring1D,
    pub playlist: Vec<PathBuf>,
    pub playlist_index: usize,
    pub slideshow_interval_secs: Option<f32>,
    slideshow_elapsed_secs: f32,
    pub dim_factor: f32,
}

/// Default bundled FurrytiesOS looping video live wallpaper path.
pub const DEFAULT_WALLPAPER_PATH: &str = furryties_theme::DEFAULT_WALLPAPER_PATH;

/// Built-in 24-second looping pastel animated wallpaper ("Furryties Lulu Pastel").
pub const LULU_PASTEL_WALLPAPER_PATH: &str = furryties_theme::LULU_PASTEL_WALLPAPER_PATH;

/// Frame-0 PNG poster fallback for "Furryties Lulu Pastel".
pub const LULU_PASTEL_POSTER_PATH: &str = furryties_theme::LULU_PASTEL_POSTER_PATH;

/// Curated pastel rose/lavender Matugen HCT seed paired with "Furryties Lulu Pastel".
pub const LULU_PASTEL_SEED_HEX: &str = furryties_theme::LULU_PASTEL_SEED_HEX;

/// Default bundled wallpaper gallery directory.
pub const DEFAULT_WALLPAPER_DIR: &str = furryties_theme::DEFAULT_WALLPAPER_DIR;

/// Decoded RGBA8 wallpaper buffer ready for GLES3 / wgpu / llvmpipe texture upload.
#[derive(Debug, Clone)]
pub struct DecodedWallpaperTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub source_path: PathBuf,
}

impl WallpaperSurface {
    pub fn new() -> Self {
        let initial = Self::resolve_or_default(None);
        let is_video = initial
            .as_deref()
            .map(furryties_theme::is_video_wallpaper_ext)
            .unwrap_or(false);
        let poster_path = initial.as_deref().and_then(|p| {
            if furryties_theme::is_video_wallpaper_ext(p) {
                Self::resolve_poster_for_video(p)
            } else {
                None
            }
        });
        let procedural_fallback = initial.is_none();
        Self {
            current: initial,
            previous: None,
            decoded: None,
            poster_path,
            is_video,
            video_paused: false,
            procedural_fallback,
            fit: WallpaperFit::Fill,
            fade: Spring1D::new(1.0, SpringConfig::FLUID),
            playlist: Self::discover_bundled_wallpapers(),
            playlist_index: 0,
            slideshow_interval_secs: None,
            slideshow_elapsed_secs: 0.0,
            dim_factor: 1.0,
        }
    }

    /// Returns all built-in looping animated (`LIVE`) wallpapers registered by FurrytiesOS
    /// (`default.mp4` and `"Furryties Lulu Pastel"` / `furryties-03.mp4`).
    pub fn builtin_live_wallpapers() -> &'static [furryties_theme::BuiltinLiveWallpaper] {
        furryties_theme::BUILTIN_LIVE_WALLPAPERS
    }

    /// Returns true if `path` refers to a built-in FurrytiesOS animated wallpaper (`default.mp4`
    /// or `furryties-03.mp4`).
    pub fn is_builtin_live_wallpaper(path: &std::path::Path) -> bool {
        furryties_theme::is_builtin_live_wallpaper(path)
    }

    /// Returns the curated Matugen HCT theme seed hex paired with a built-in wallpaper
    /// (e.g. `Some("#E8A2B8")` for `furryties-03.mp4`).
    pub fn preset_seed_for_path(path: &std::path::Path) -> Option<&'static str> {
        furryties_theme::preset_seed_for_wallpaper(path)
    }

    /// Resolves a readable frame-0 PNG poster for a video wallpaper, preferring a sibling
    /// `*-poster.png`, then built-in poster paths (`furryties-03-poster.png`, `default-poster.png`),
    /// and finally on-demand `ffmpeg` extraction.
    pub fn resolve_poster_for_video(path: &std::path::Path) -> Option<PathBuf> {
        furryties_theme::resolve_or_extract_video_poster(path)
            .ok()
            .or_else(|| furryties_theme::resolve_builtin_poster_fallback(path))
    }

    /// Discovers bundled video and image wallpapers in `/usr/share/backgrounds/furryties`
    /// (falling back to repository `assets/wallpapers` during local development).
    pub fn discover_bundled_wallpapers() -> Vec<PathBuf> {
        let system_wallpapers =
            furryties_theme::discover_wallpapers(std::path::Path::new(DEFAULT_WALLPAPER_DIR));
        if !system_wallpapers.is_empty() {
            return system_wallpapers;
        }
        furryties_theme::discover_wallpapers(std::path::Path::new("assets/wallpapers"))
    }

    /// Resolves a requested wallpaper path with graceful fallback to the bundled default media.
    pub fn resolve_or_default(requested: Option<&std::path::Path>) -> Option<PathBuf> {
        if let Some(p) = requested {
            if p.is_file() {
                return Some(p.to_path_buf());
            }
        }
        if let Some(resolved) = furryties_theme::resolve_default_wallpaper_path() {
            return Some(resolved);
        }
        let bundled = PathBuf::from(DEFAULT_WALLPAPER_PATH);
        if bundled.is_file() {
            return Some(bundled);
        }
        let bundled_static = PathBuf::from(furryties_theme::DEFAULT_STATIC_WALLPAPER_PATH);
        if bundled_static.is_file() {
            return Some(bundled_static);
        }
        None
    }

    /// Decodes a static PNG/JPEG/WebP wallpaper or the instant frame-0 poster of a video
    /// wallpaper into RGBA8 pixels for GPU or `llvmpipe` upload.
    /// If `requested` is missing or corrupt, falls back to the bundled default wallpaper.
    /// Returns `None` only when no readable media exists on disk (triggering shader gradient fallback).
    pub fn decode_rgba(requested: Option<&std::path::Path>) -> Option<DecodedWallpaperTexture> {
        let decode_one = |p: &std::path::Path| -> Option<DecodedWallpaperTexture> {
            if !p.is_file() {
                return None;
            }
            let image_path = if furryties_theme::is_video_wallpaper_ext(p) {
                Self::resolve_poster_for_video(p)?
            } else {
                p.to_path_buf()
            };
            let img = image::open(&image_path).ok()?.to_rgba8();
            let (width, height) = img.dimensions();
            if width == 0 || height == 0 {
                return None;
            }
            Some(DecodedWallpaperTexture {
                width,
                height,
                rgba: img.into_raw(),
                source_path: p.to_path_buf(),
            })
        };

        if let Some(p) = requested {
            if let Some(tex) = decode_one(p) {
                return Some(tex);
            }
        }
        if let Some(fallback_path) = Self::resolve_or_default(None) {
            if let Some(tex) = decode_one(&fallback_path) {
                return Some(tex);
            }
        }
        for static_fallback in [
            std::path::Path::new(furryties_theme::DEFAULT_STATIC_WALLPAPER_PATH),
            std::path::Path::new("assets/wallpapers/default-poster.png"),
            std::path::Path::new("assets/wallpapers/furryties-03-poster.png"),
            std::path::Path::new("assets/wallpapers/default.jpg"),
        ] {
            if let Some(tex) = decode_one(static_fallback) {
                return Some(tex);
            }
        }
        None
    }

    /// Loads and decodes the active or bundled default FurrytiesOS wallpaper into memory.
    /// For video wallpapers, decodes the poster frame for instant frame-0 presentation.
    pub fn load_default_wallpaper(&mut self) -> bool {
        let decoded = Self::decode_rgba(self.current.as_deref());
        if let Some(tex) = decoded {
            let src = tex.source_path.clone();
            self.is_video = furryties_theme::is_video_wallpaper_ext(&src);
            self.poster_path = if self.is_video {
                Self::resolve_poster_for_video(&src)
            } else {
                None
            };
            self.current = Some(src);
            self.decoded = Some(tex);
            self.procedural_fallback = false;
            true
        } else {
            self.decoded = None;
            self.is_video = false;
            self.poster_path = None;
            self.procedural_fallback = true;
            false
        }
    }

    pub fn transition_to(&mut self, path: PathBuf) {
        if self.current.as_ref() == Some(&path) && self.decoded.is_some() {
            return;
        }
        self.previous = self.current.take();
        let decoded = Self::decode_rgba(Some(path.as_path()));
        let effective_path = decoded
            .as_ref()
            .map(|d| d.source_path.clone())
            .unwrap_or(path);
        self.is_video = furryties_theme::is_video_wallpaper_ext(&effective_path);
        self.poster_path = if self.is_video {
            Self::resolve_poster_for_video(&effective_path)
        } else {
            None
        };
        self.procedural_fallback = decoded.is_none();
        self.decoded = decoded;
        self.current = Some(effective_path);
        self.fade = Spring1D::new(0.0, SpringConfig::FLUID);
        self.fade.set_target(1.0);
        self.slideshow_elapsed_secs = 0.0;
    }

    pub fn set_video_paused(&mut self, paused: bool) {
        self.video_paused = paused;
    }

    pub fn set_playlist(&mut self, paths: Vec<PathBuf>, interval_secs: Option<f32>) {
        self.playlist = paths;
        self.playlist_index = 0;
        self.slideshow_interval_secs = interval_secs;
        self.slideshow_elapsed_secs = 0.0;
        if let Some(first) = self.playlist.first().cloned() {
            self.transition_to(first);
        }
    }

    pub fn advance_slideshow(&mut self) -> Option<PathBuf> {
        if self.playlist.is_empty() {
            return None;
        }
        self.playlist_index = (self.playlist_index + 1) % self.playlist.len();
        let next = self.playlist[self.playlist_index].clone();
        self.transition_to(next.clone());
        Some(next)
    }

    pub fn step(&mut self, dt: f32) -> f32 {
        if let Some(interval) = self.slideshow_interval_secs {
            if self.playlist.len() > 1 && interval > 1.0 {
                self.slideshow_elapsed_secs += dt;
                if self.slideshow_elapsed_secs >= interval {
                    self.advance_slideshow();
                }
            }
        }
        let alpha = self.fade.step(dt).clamp(0.0, 1.0);
        if self.fade.is_at_rest() {
            self.previous = None;
        }
        alpha
    }

    /// Computes source UV crop and destination viewport rect for an image of `(img_w, img_h)`
    /// placed on an output of `(out_w, out_h)`.
    pub fn compute_crop(&self, img_w: f32, img_h: f32, out_w: f32, out_h: f32) -> WallpaperUvCrop {
        let iw = img_w.max(1.0);
        let ih = img_h.max(1.0);
        let ow = out_w.max(1.0);
        let oh = out_h.max(1.0);
        let img_ar = iw / ih;
        let out_ar = ow / oh;

        match self.fit {
            WallpaperFit::Stretch => WallpaperUvCrop {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                dst: Rect::new(0.0, 0.0, ow, oh),
            },
            WallpaperFit::Fill => {
                if img_ar > out_ar {
                    let visible_u = out_ar / img_ar;
                    let pad = (1.0 - visible_u) * 0.5;
                    WallpaperUvCrop {
                        u0: pad,
                        v0: 0.0,
                        u1: 1.0 - pad,
                        v1: 1.0,
                        dst: Rect::new(0.0, 0.0, ow, oh),
                    }
                } else {
                    let visible_v = img_ar / out_ar;
                    let pad = (1.0 - visible_v) * 0.5;
                    WallpaperUvCrop {
                        u0: 0.0,
                        v0: pad,
                        u1: 1.0,
                        v1: 1.0 - pad,
                        dst: Rect::new(0.0, 0.0, ow, oh),
                    }
                }
            }
            WallpaperFit::Fit => {
                if img_ar > out_ar {
                    let h = ow / img_ar;
                    WallpaperUvCrop {
                        u0: 0.0,
                        v0: 0.0,
                        u1: 1.0,
                        v1: 1.0,
                        dst: Rect::new(0.0, (oh - h) * 0.5, ow, h),
                    }
                } else {
                    let w = oh * img_ar;
                    WallpaperUvCrop {
                        u0: 0.0,
                        v0: 0.0,
                        u1: 1.0,
                        v1: 1.0,
                        dst: Rect::new((ow - w) * 0.5, 0.0, w, oh),
                    }
                }
            }
            WallpaperFit::Center => WallpaperUvCrop {
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                dst: Rect::new((ow - iw) * 0.5, (oh - ih) * 0.5, iw, ih),
            },
        }
    }

    /// Computes a gentle ambient tint color based on local hour (`0..24`) for night-light harmony.
    pub fn circadian_tint(hour_24: u32) -> ColorRGBA {
        match hour_24 {
            6..=9 => ColorRGBA::new(1.0, 0.96, 0.92, 0.06),
            10..=16 => ColorRGBA::new(1.0, 1.0, 1.0, 0.0),
            17..=20 => ColorRGBA::new(1.0, 0.88, 0.78, 0.08),
            _ => ColorRGBA::new(0.10, 0.12, 0.20, 0.16),
        }
    }
}

impl Default for WallpaperSurface {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn recognizes_lulu_pastel_live_wallpaper_poster_and_seed() {
        let lulu_installed = Path::new(LULU_PASTEL_WALLPAPER_PATH);
        assert!(furryties_theme::is_video_wallpaper_ext(lulu_installed));
        assert!(WallpaperSurface::is_builtin_live_wallpaper(lulu_installed));
        assert!(WallpaperSurface::is_builtin_live_wallpaper(Path::new(
            DEFAULT_WALLPAPER_PATH
        )));
        assert_eq!(
            WallpaperSurface::preset_seed_for_path(lulu_installed),
            Some("#E8A2B8")
        );

        let dir = std::env::temp_dir().join(format!(
            "furryties-shell-lulu-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let video = dir.join("furryties-03.mp4");
        let poster = dir.join("furryties-03-poster.png");
        std::fs::write(&video, b"lulu-mp4-stub").expect("write stub mp4");
        image::RgbaImage::from_pixel(16, 9, image::Rgba([0xE8, 0xA2, 0xB8, 0xFF]))
            .save(&poster)
            .expect("write lulu poster png");

        assert_eq!(
            WallpaperSurface::resolve_poster_for_video(&video).as_deref(),
            Some(poster.as_path())
        );

        let mut surface = WallpaperSurface::new();
        surface.transition_to(video.clone());
        assert!(surface.is_video);
        assert_eq!(surface.current.as_deref(), Some(video.as_path()));
        assert_eq!(surface.poster_path.as_deref(), Some(poster.as_path()));
        assert!(!surface.procedural_fallback);
        let decoded = surface.decoded.as_ref().expect("poster decoded to RGBA");
        assert_eq!((decoded.width, decoded.height), (16, 9));
        assert_eq!(decoded.rgba.len(), 16 * 9 * 4);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
