//! Analytical damped harmonic spring solver (`Spring1D`, `Spring2D`) for
//! butter-smooth window geometry, dock magnification, and interactive states.

use crate::math::Vec2;

/// Spring tuning parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    /// Spring stiffness `k` (higher = snappier).
    pub stiffness: f32,
    /// Damping ratio `zeta` (`< 1.0` underdamped, `== 1.0` critical, `> 1.0` overdamped).
    pub damping_ratio: f32,
    /// Position & velocity rest threshold.
    pub rest_epsilon: f32,
}

impl SpringConfig {
    /// Snappy, critically damped UI interaction spring.
    pub const SNAPPY: Self = Self {
        stiffness: 380.0,
        damping_ratio: 0.92,
        rest_epsilon: 0.001,
    };

    /// Gentle, fluid window/panel motion spring.
    pub const FLUID: Self = Self {
        stiffness: 220.0,
        damping_ratio: 0.86,
        rest_epsilon: 0.001,
    };
}

impl Default for SpringConfig {
    fn default() -> Self {
        Self::SNAPPY
    }
}

/// 1D analytical damped harmonic oscillator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub config: SpringConfig,
}

impl Spring1D {
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            config,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn is_at_rest(&self) -> bool {
        (self.value - self.target).abs() <= self.config.rest_epsilon
            && self.velocity.abs() <= self.config.rest_epsilon
    }

    /// Advances the spring analytically by `dt` seconds.
    pub fn step(&mut self, dt: f32) -> f32 {
        if dt <= 0.0 || self.is_at_rest() {
            if self.is_at_rest() {
                self.value = self.target;
                self.velocity = 0.0;
            }
            return self.value;
        }

        let omega = self.config.stiffness.max(0.01).sqrt();
        let zeta = self.config.damping_ratio.max(0.01);
        let x0 = self.value - self.target;
        let v0 = self.velocity;

        let (x, v) = if (zeta - 1.0).abs() < 1e-4 {
            // Critically damped
            let exp = (-omega * dt).exp();
            let c1 = x0;
            let c2 = v0 + omega * x0;
            let x = (c1 + c2 * dt) * exp;
            let v = (c2 - omega * (c1 + c2 * dt)) * exp;
            (x, v)
        } else if zeta < 1.0 {
            // Underdamped
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let exp = (-zeta * omega * dt).exp();
            let c1 = x0;
            let c2 = (v0 + zeta * omega * x0) / omega_d;
            let cos = (omega_d * dt).cos();
            let sin = (omega_d * dt).sin();
            let x = exp * (c1 * cos + c2 * sin);
            let v = exp
                * ((c2 * omega_d - c1 * zeta * omega) * cos
                    - (c1 * omega_d + c2 * zeta * omega) * sin);
            (x, v)
        } else {
            // Overdamped
            let root = (zeta * zeta - 1.0).sqrt();
            let r1 = -omega * (zeta - root);
            let r2 = -omega * (zeta + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let e1 = (r1 * dt).exp();
            let e2 = (r2 * dt).exp();
            let x = c1 * e1 + c2 * e2;
            let v = c1 * r1 * e1 + c2 * r2 * e2;
            (x, v)
        };

        self.value = self.target + x;
        self.velocity = v;

        if self.is_at_rest() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }
}

/// 2D spring pairing two independent [`Spring1D`] axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    pub fn new(initial: Vec2, config: SpringConfig) -> Self {
        Self {
            x: Spring1D::new(initial.x, config),
            y: Spring1D::new(initial.y, config),
        }
    }

    pub fn set_target(&mut self, target: Vec2) {
        self.x.set_target(target.x);
        self.y.set_target(target.y);
    }

    pub fn value(&self) -> Vec2 {
        Vec2::new(self.x.value, self.y.value)
    }

    pub fn step(&mut self, dt: f32) -> Vec2 {
        Vec2::new(self.x.step(dt), self.y.step(dt))
    }

    pub fn is_at_rest(&self) -> bool {
        self.x.is_at_rest() && self.y.is_at_rest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let mut s = Spring1D::new(0.0, SpringConfig::SNAPPY);
        s.set_target(100.0);
        for _ in 0..120 {
            s.step(1.0 / 60.0);
        }
        assert!((s.value - 100.0).abs() < 0.05);
        assert!(s.is_at_rest());
    }
}
