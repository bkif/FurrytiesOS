//! Cubic-bezier easing solver, Material/Apple standard curves, OKLab `SpringColor`,
//! and `SpringRect` for fluid UI state transitions.

use crate::color::Oklab;
use crate::math::{ColorRGBA, Rect};
use crate::physics::{Spring1D, SpringConfig};

/// Cubic Bezier easing curve `(0,0) -> (x1,y1) -> (x2,y2) -> (1,1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    pub const LINEAR: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    pub const EASE_STANDARD: Self = Self::new(0.2, 0.0, 0.0, 1.0);
    pub const EASE_EMPHASIZED: Self = Self::new(0.05, 0.7, 0.1, 1.0);
    pub const EASE_DECELERATE: Self = Self::new(0.0, 0.0, 0.2, 1.0);
    pub const EASE_ACCELERATE: Self = Self::new(0.3, 0.0, 1.0, 1.0);

    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    #[inline]
    fn sample_x(self, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * self.x1 + 3.0 * u * t * t * self.x2 + t * t * t
    }

    #[inline]
    fn sample_dx(self, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * self.x1 + 6.0 * u * t * (self.x2 - self.x1) + 3.0 * t * t * (1.0 - self.x2)
    }

    #[inline]
    fn sample_y(self, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * self.y1 + 3.0 * u * t * t * self.y2 + t * t * t
    }

    /// Evaluates the easing curve at normalized time `x` in `[0.0, 1.0]` using
    /// Newton-Raphson iteration with bisection fallback.
    pub fn eval(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }

        let mut t = x;
        for _ in 0..8 {
            let err = self.sample_x(t) - x;
            if err.abs() < 1e-5 {
                return self.sample_y(t);
            }
            let dx = self.sample_dx(t);
            if dx.abs() < 1e-6 {
                break;
            }
            t = (t - err / dx).clamp(0.0, 1.0);
        }

        // Bisection fallback for steep slopes
        let mut lo = 0.0f32;
        let mut hi = 1.0f32;
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            if self.sample_x(mid) < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.sample_y(0.5 * (lo + hi))
    }
}

/// 4-channel perceptual OKLab spring for flicker-free color transitions.
#[derive(Debug, Clone, Copy)]
pub struct SpringColor {
    l: Spring1D,
    a: Spring1D,
    b: Spring1D,
    alpha: Spring1D,
}

impl SpringColor {
    pub fn new(initial: ColorRGBA, config: SpringConfig) -> Self {
        let ok = Oklab::from_srgb(initial);
        Self {
            l: Spring1D::new(ok.l, config),
            a: Spring1D::new(ok.a, config),
            b: Spring1D::new(ok.b, config),
            alpha: Spring1D::new(ok.alpha, config),
        }
    }

    pub fn set_target(&mut self, target: ColorRGBA) {
        let ok = Oklab::from_srgb(target);
        self.l.set_target(ok.l);
        self.a.set_target(ok.a);
        self.b.set_target(ok.b);
        self.alpha.set_target(ok.alpha);
    }

    pub fn step(&mut self, dt: f32) -> ColorRGBA {
        let ok = Oklab {
            l: self.l.step(dt),
            a: self.a.step(dt),
            b: self.b.step(dt),
            alpha: self.alpha.step(dt),
        };
        ok.to_srgb()
    }

    pub fn is_at_rest(&self) -> bool {
        self.l.is_at_rest()
            && self.a.is_at_rest()
            && self.b.is_at_rest()
            && self.alpha.is_at_rest()
    }
}

/// 4-axis spring animating a [`Rect`] smoothly across layout changes.
#[derive(Debug, Clone, Copy)]
pub struct SpringRect {
    pub x: Spring1D,
    pub y: Spring1D,
    pub w: Spring1D,
    pub h: Spring1D,
}

impl SpringRect {
    pub fn new(initial: Rect, config: SpringConfig) -> Self {
        Self {
            x: Spring1D::new(initial.x, config),
            y: Spring1D::new(initial.y, config),
            w: Spring1D::new(initial.width, config),
            h: Spring1D::new(initial.height, config),
        }
    }

    pub fn set_target(&mut self, target: Rect) {
        self.x.set_target(target.x);
        self.y.set_target(target.y);
        self.w.set_target(target.width);
        self.h.set_target(target.height);
    }

    pub fn step(&mut self, dt: f32) -> Rect {
        Rect::new(
            self.x.step(dt),
            self.y.step(dt),
            self.w.step(dt).max(0.0),
            self.h.step(dt).max(0.0),
        )
    }

    pub fn is_at_rest(&self) -> bool {
        self.x.is_at_rest() && self.y.is_at_rest() && self.w.is_at_rest() && self.h.is_at_rest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_endpoints_and_monotonicity() {
        let curve = CubicBezier::EASE_STANDARD;
        assert_eq!(curve.eval(0.0), 0.0);
        assert_eq!(curve.eval(1.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=20 {
            let y = curve.eval(i as f32 / 20.0);
            assert!(y >= prev - 1e-4);
            prev = y;
        }
    }

    #[test]
    fn spring_color_converges_to_target() {
        let mut sc = SpringColor::new(ColorRGBA::BLACK, SpringConfig::SNAPPY);
        sc.set_target(ColorRGBA::from_hex("#00B4D8", 0.8));
        let mut last = ColorRGBA::BLACK;
        for _ in 0..180 {
            last = sc.step(1.0 / 60.0);
        }
        assert!(sc.is_at_rest());
        assert!((last.a - 0.8).abs() < 0.02);
    }
}
