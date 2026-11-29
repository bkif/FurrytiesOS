//! High-precision 2D geometry, 3x3 affine transforms, and rounded-rectangle SDF math.

use crate::math::{CornerRadii, Rect, Vec2};
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};

/// 4D vector for homogeneous coordinates, shader uniforms, and RGBA packing.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable, Serialize, Deserialize)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Vec4 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z + self.w * rhs.w
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
            self.z + (other.z - self.z) * t,
            self.w + (other.w - self.w) * t,
        )
    }
}

impl Add for Vec4 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z, self.w + rhs.w)
    }
}

impl Sub for Vec4 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z, self.w - rhs.w)
    }
}

impl Mul<f32> for Vec4 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s, self.w * s)
    }
}

/// 2D affine transform stored as `[a, b, c, d, tx, ty]` representing:
/// ```text
/// | a  c  tx |
/// | b  d  ty |
/// | 0  0   1 |
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Transform2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub const fn translation(x: f32, y: f32) -> Self {
        Self {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    pub fn rotation(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Composes `self * rhs` (applies `rhs` first, then `self`).
    pub fn then(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    pub fn determinant(self) -> f32 {
        self.a * self.d - self.b * self.c
    }

    /// Inverts the affine transform if non-singular.
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() < 1e-8 {
            return None;
        }
        let inv = 1.0 / det;
        Some(Self {
            a: self.d * inv,
            b: -self.b * inv,
            c: -self.c * inv,
            d: self.a * inv,
            tx: (self.c * self.ty - self.d * self.tx) * inv,
            ty: (self.b * self.tx - self.a * self.ty) * inv,
        })
    }

    pub fn transform_point(self, p: Vec2) -> Vec2 {
        Vec2::new(
            self.a * p.x + self.c * p.y + self.tx,
            self.b * p.x + self.d * p.y + self.ty,
        )
    }

    /// Transforms an axis-aligned rectangle and returns its axis-aligned bounding box.
    pub fn transform_rect_aabb(self, r: Rect) -> Rect {
        let corners = [
            self.transform_point(Vec2::new(r.x, r.y)),
            self.transform_point(Vec2::new(r.x + r.width, r.y)),
            self.transform_point(Vec2::new(r.x, r.y + r.height)),
            self.transform_point(Vec2::new(r.x + r.width, r.y + r.height)),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for c in corners {
            min_x = min_x.min(c.x);
            min_y = min_y.min(c.y);
            max_x = max_x.max(c.x);
            max_y = max_y.max(c.y);
        }
        Rect::new(min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    }

    /// Exports as a column-major 3x3 matrix for GLSL `mat3` uniforms.
    pub const fn to_mat3_cols(self) -> [[f32; 3]; 3] {
        [
            [self.a, self.b, 0.0],
            [self.c, self.d, 0.0],
            [self.tx, self.ty, 1.0],
        ]
    }
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// Rectangle with per-corner rounding radii and exact signed-distance field (SDF) math.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RoundedRect {
    pub rect: Rect,
    pub radii: CornerRadii,
}

impl RoundedRect {
    pub const fn new(rect: Rect, radii: CornerRadii) -> Self {
        Self { rect, radii }
    }

    pub const fn uniform(rect: Rect, radius: f32) -> Self {
        Self {
            rect,
            radii: CornerRadii::uniform(radius),
        }
    }

    /// Evaluates the exact signed distance from `point` to the rounded-rect perimeter.
    /// Negative values are inside, `0.0` is on the boundary, positive values are outside.
    pub fn sdf(self, point: Vec2) -> f32 {
        let half_w = self.rect.width * 0.5;
        let half_h = self.rect.height * 0.5;
        let center = self.rect.center();
        let p = Vec2::new(point.x - center.x, point.y - center.y);

        let r = if p.x >= 0.0 {
            if p.y >= 0.0 {
                self.radii.bottom_right
            } else {
                self.radii.top_right
            }
        } else if p.y >= 0.0 {
            self.radii.bottom_left
        } else {
            self.radii.top_left
        };
        let clamped_r = r.clamp(0.0, half_w.min(half_h));

        let qx = p.x.abs() - half_w + clamped_r;
        let qy = p.y.abs() - half_h + clamped_r;
        let outside = Vec2::new(qx.max(0.0), qy.max(0.0)).length();
        let inside = qx.max(qy).min(0.0);
        outside + inside - clamped_r
    }

    /// Returns `true` if `point` lies inside or on the rounded-rect boundary.
    pub fn contains(self, point: Vec2) -> bool {
        self.sdf(point) <= 0.0
    }

    /// Computes the outward unit normal at `point` via central finite differences.
    pub fn normal_at(self, point: Vec2) -> Vec2 {
        const EPS: f32 = 0.25;
        let dx = self.sdf(Vec2::new(point.x + EPS, point.y))
            - self.sdf(Vec2::new(point.x - EPS, point.y));
        let dy = self.sdf(Vec2::new(point.x, point.y + EPS))
            - self.sdf(Vec2::new(point.x, point.y - EPS));
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1e-6 {
            Vec2::new(dx / len, dy / len)
        } else {
            Vec2::new(0.0, -1.0)
        }
    }
}

/// Returns the intersection of two rectangles, or `None` if disjoint.
pub fn rect_intersect(a: Rect, b: Rect) -> Option<Rect> {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.width).min(b.x + b.width);
    let y2 = (a.y + a.height).min(b.y + b.height);
    if x2 > x1 && y2 > y1 {
        Some(Rect::new(x1, y1, x2 - x1, y2 - y1))
    } else {
        None
    }
}

/// Returns the smallest bounding rectangle enclosing both `a` and `b`.
pub fn rect_union(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.min(b.x);
    let y1 = a.y.min(b.y);
    let x2 = (a.x + a.width).max(b.x + b.width);
    let y2 = (a.y + a.height).max(b.y + b.height);
    Rect::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_inverse_roundtrips_points() {
        let t = Transform2D::translation(40.0, -15.0)
            .then(Transform2D::rotation(0.65))
            .then(Transform2D::scale(1.5, 2.0));
        let inv = t.inverse().unwrap();
        let p = Vec2::new(12.5, -8.25);
        let mapped = inv.transform_point(t.transform_point(p));
        assert!((mapped.x - p.x).abs() < 1e-4);
        assert!((mapped.y - p.y).abs() < 1e-4);
    }

    #[test]
    fn rounded_rect_sdf_excludes_clipped_corner() {
        let rr = RoundedRect::uniform(Rect::new(0.0, 0.0, 100.0, 100.0), 20.0);
        assert!(rr.contains(Vec2::new(50.0, 50.0)));
        assert!(!rr.contains(Vec2::new(1.0, 1.0)));
        assert!(rr.contains(Vec2::new(20.0, 20.0)));
    }

    #[test]
    fn rect_intersect_and_union() {
        let a = Rect::new(0.0, 0.0, 100.0, 100.0);
        let b = Rect::new(50.0, 50.0, 100.0, 100.0);
        assert_eq!(rect_intersect(a, b), Some(Rect::new(50.0, 50.0, 50.0, 50.0)));
        assert_eq!(rect_union(a, b), Rect::new(0.0, 0.0, 150.0, 150.0));
    }
}
