//! Perceptual HSV/HSL Liquid Glass color picker widget with 2D saturation-value
//! plane, hue rail, alpha slider, hex parsing/formatting, and curated swatch presets.

use crate::math::{ColorRGBA, CornerRadii, Rect, Vec2};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Active dragging surface inside [`ColorPicker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorDragTarget {
    None,
    SvPlane,
    HueRail,
    AlphaRail,
}

/// Interactive color picker widget used by `furryties-settings` and theme studio panels.
#[derive(Debug, Clone)]
pub struct ColorPicker {
    pub id: u64,
    /// Hue in `[0.0, 360.0)`.
    pub hue: f32,
    /// Saturation in `[0.0, 1.0]`.
    pub saturation: f32,
    /// Value/brightness in `[0.0, 1.0]`.
    pub value: f32,
    /// Alpha in `[0.0, 1.0]`.
    pub alpha: f32,
    pub show_alpha: bool,
    pub swatches: Vec<ColorRGBA>,
    pub drag_target: ColorDragTarget,
}

impl ColorPicker {
    pub fn new(id: u64, initial: ColorRGBA) -> Self {
        let (h, s, v) = rgba_to_hsv(initial);
        Self {
            id,
            hue: h,
            saturation: s,
            value: v,
            alpha: initial.a,
            show_alpha: true,
            swatches: vec![
                ColorRGBA::from_hex("#6750A4", 1.0),
                ColorRGBA::from_hex("#00B4D8", 1.0),
                ColorRGBA::from_hex("#2A9D8F", 1.0),
                ColorRGBA::from_hex("#E63946", 1.0),
                ColorRGBA::from_hex("#FFB703", 1.0),
                ColorRGBA::from_hex("#7C4DFF", 1.0),
                ColorRGBA::from_hex("#EC407A", 1.0),
                ColorRGBA::from_hex("#26C6DA", 1.0),
            ],
            drag_target: ColorDragTarget::None,
        }
    }

    pub fn color(&self) -> ColorRGBA {
        hsv_to_rgba(self.hue, self.saturation, self.value, self.alpha)
    }

    pub fn set_color(&mut self, c: ColorRGBA) {
        let (h, s, v) = rgba_to_hsv(c);
        self.hue = h;
        self.saturation = s;
        self.value = v;
        self.alpha = c.a.clamp(0.0, 1.0);
    }

    pub fn to_hex(&self) -> String {
        let c = self.color();
        format!(
            "#{:02X}{:02X}{:02X}",
            (c.r * 255.0).round() as u8,
            (c.g * 255.0).round() as u8,
            (c.b * 255.0).round() as u8
        )
    }

    pub fn set_from_hex(&mut self, hex: &str) -> bool {
        let trimmed = hex.trim().trim_start_matches('#');
        if trimmed.len() != 6 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        let c = ColorRGBA::from_hex(hex, self.alpha);
        self.set_color(c);
        true
    }

    /// Computes sub-rects `(sv_plane, hue_rail, alpha_rail, swatch_rects)` inside `bounds`.
    pub fn sub_layout(&self, bounds: Rect) -> (Rect, Rect, Option<Rect>, Vec<Rect>) {
        let pad = 12.0;
        let inner_w = (bounds.width - pad * 2.0).max(80.0);
        let sv_h = (bounds.height * 0.56).clamp(80.0, 200.0);
        let sv_rect = Rect::new(bounds.x + pad, bounds.y + pad, inner_w, sv_h);

        let hue_y = sv_rect.y + sv_rect.height + 10.0;
        let hue_rect = Rect::new(bounds.x + pad, hue_y, inner_w, 16.0);

        let (alpha_rect, mut next_y) = if self.show_alpha {
            let r = Rect::new(bounds.x + pad, hue_y + 24.0, inner_w, 16.0);
            (Some(r), r.y + r.height + 12.0)
        } else {
            (None, hue_y + 26.0)
        };

        let mut swatch_rects = Vec::with_capacity(self.swatches.len());
        let sw_size = 22.0;
        let sw_gap = 6.0;
        let mut sx = bounds.x + pad;
        for _ in &self.swatches {
            if sx + sw_size > bounds.x + bounds.width - pad {
                sx = bounds.x + pad;
                next_y += sw_size + sw_gap;
            }
            swatch_rects.push(Rect::new(sx, next_y, sw_size, sw_size));
            sx += sw_size + sw_gap;
        }

        (sv_rect, hue_rect, alpha_rect, swatch_rects)
    }

    /// Processes pointer press/drag interaction, returning `true` when the color changed.
    pub fn pointer_interact(&mut self, pos: Vec2, bounds: Rect, pressed: bool) -> bool {
        let (sv, hue_r, alpha_r, swatches) = self.sub_layout(bounds);

        if pressed {
            if sv.contains(pos) {
                self.drag_target = ColorDragTarget::SvPlane;
            } else if hue_r.contains(pos) {
                self.drag_target = ColorDragTarget::HueRail;
            } else if alpha_r.is_some_and(|r| r.contains(pos)) {
                self.drag_target = ColorDragTarget::AlphaRail;
            } else {
                for (idx, r) in swatches.iter().enumerate() {
                    if r.contains(pos) {
                        self.set_color(self.swatches[idx]);
                        self.drag_target = ColorDragTarget::None;
                        return true;
                    }
                }
                self.drag_target = ColorDragTarget::None;
            }
        }

        match self.drag_target {
            ColorDragTarget::SvPlane => {
                self.saturation = ((pos.x - sv.x) / sv.width.max(1.0)).clamp(0.0, 1.0);
                self.value = (1.0 - (pos.y - sv.y) / sv.height.max(1.0)).clamp(0.0, 1.0);
                true
            }
            ColorDragTarget::HueRail => {
                let t = ((pos.x - hue_r.x) / hue_r.width.max(1.0)).clamp(0.0, 0.9999);
                self.hue = t * 360.0;
                true
            }
            ColorDragTarget::AlphaRail => {
                if let Some(ar) = alpha_r {
                    self.alpha = ((pos.x - ar.x) / ar.width.max(1.0)).clamp(0.0, 1.0);
                    return true;
                }
                false
            }
            ColorDragTarget::None => false,
        }
    }

    pub fn pointer_release(&mut self) {
        self.drag_target = ColorDragTarget::None;
    }
}

impl StatefulWidget for ColorPicker {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, _dt: f32) {}

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        batch.push_glass(rect, CornerRadii::uniform(14.0), ctx.theme.glass, z);
        let (sv, hue_r, alpha_r, swatches) = self.sub_layout(rect);

        // Render pure-hue base for SV plane + cursor indicator
        let pure_hue = hsv_to_rgba(self.hue, 1.0, 1.0, 1.0);
        batch.push_quad(sv, CornerRadii::uniform(8.0), pure_hue, 0.0, z + 0.1);
        let cx = sv.x + self.saturation * sv.width;
        let cy = sv.y + (1.0 - self.value) * sv.height;
        batch.push_quad(
            Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
            CornerRadii::PILL,
            self.color(),
            2.0,
            z + 0.25,
        );

        // 12-segment hue spectrum rail
        let segs = 12;
        let seg_w = hue_r.width / segs as f32;
        for i in 0..segs {
            let seg_rect = Rect::new(hue_r.x + i as f32 * seg_w, hue_r.y, seg_w + 0.5, hue_r.height);
            let h = (i as f32 / segs as f32) * 360.0;
            batch.push_quad(
                seg_rect,
                CornerRadii::uniform(if i == 0 || i == segs - 1 { 6.0 } else { 0.0 }),
                hsv_to_rgba(h, 1.0, 1.0, 1.0),
                0.0,
                z + 0.1,
            );
        }
        let hx = hue_r.x + (self.hue / 360.0) * hue_r.width;
        batch.push_quad(
            Rect::new(hx - 3.0, hue_r.y - 2.0, 6.0, hue_r.height + 4.0),
            CornerRadii::PILL,
            ColorRGBA::new(1.0, 1.0, 1.0, 0.95),
            0.0,
            z + 0.25,
        );

        if let Some(ar) = alpha_r {
            batch.push_quad(ar, CornerRadii::PILL, self.color(), 0.0, z + 0.1);
            let ax = ar.x + self.alpha * ar.width;
            batch.push_quad(
                Rect::new(ax - 3.0, ar.y - 2.0, 6.0, ar.height + 4.0),
                CornerRadii::PILL,
                ColorRGBA::new(1.0, 1.0, 1.0, 0.95),
                0.0,
                z + 0.25,
            );
        }

        for (sw, sr) in self.swatches.iter().zip(swatches.iter()) {
            batch.push_quad(*sr, CornerRadii::uniform(6.0), *sw, 0.0, z + 0.15);
        }
    }
}

/// Converts RGBA (`0..=1`) to HSV (`h: 0..360`, `s: 0..1`, `v: 0..1`).
pub fn rgba_to_hsv(c: ColorRGBA) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - c.r).abs() <= 1e-6 {
        60.0 * (((c.g - c.b) / delta).rem_euclid(6.0))
    } else if (max - c.g).abs() <= 1e-6 {
        60.0 * (((c.b - c.r) / delta) + 2.0)
    } else {
        60.0 * (((c.r - c.g) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.rem_euclid(360.0), s, max)
}

/// Converts HSV + alpha to RGBA (`0..=1`).
pub fn hsv_to_rgba(hue: f32, sat: f32, val: f32, alpha: f32) -> ColorRGBA {
    let h = hue.rem_euclid(360.0);
    let s = sat.clamp(0.0, 1.0);
    let v = val.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    ColorRGBA::new(r + m, g + m, b + m, alpha.clamp(0.0, 1.0))
}
