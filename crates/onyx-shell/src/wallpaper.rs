//! Multi-output Liquid Glass wallpaper surface controller with spring cross-fade,
//! fit-mode UV calculation, time-of-day ambient tinting, slideshow rotation,
//! and Material You 3 palette extraction hooks.

use onyx_ui::math::{ColorRGBA, Rect};
use onyx_ui::physics::{Spring1D, SpringConfig};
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

/// Manages active and previous wallpaper paths with spring-driven cross-fade and slideshow.
#[derive(Debug, Clone)]
pub struct WallpaperSurface {
    pub current: Option<PathBuf>,
    pub previous: Option<PathBuf>,
    pub fit: WallpaperFit,
    pub fade: Spring1D,
    pub playlist: Vec<PathBuf>,
    pub playlist_index: usize,
    pub slideshow_interval_secs: Option<f32>,
    slideshow_elapsed_secs: f32,
    pub dim_factor: f32,
}

impl WallpaperSurface {
    pub fn new() -> Self {
        Self {
            current: None,
            previous: None,
            fit: WallpaperFit::Fill,
            fade: Spring1D::new(1.0, SpringConfig::FLUID),
            playlist: Vec::new(),
            playlist_index: 0,
            slideshow_interval_secs: None,
            slideshow_elapsed_secs: 0.0,
            dim_factor: 1.0,
        }
    }

    pub fn transition_to(&mut self, path: PathBuf) {
        if self.current.as_ref() == Some(&path) {
            return;
        }
        self.previous = self.current.take();
        self.current = Some(path);
        self.fade = Spring1D::new(0.0, SpringConfig::FLUID);
        self.fade.set_target(1.0);
        self.slideshow_elapsed_secs = 0.0;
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
