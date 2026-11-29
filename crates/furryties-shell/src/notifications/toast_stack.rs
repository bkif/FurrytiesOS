//! Animated Liquid Glass toast notification stack with spring entrance/exit,
//! hover-paused auto-expiry timers, and swipe-to-dismiss kinematics.

use furryties_ipc::types::{NotificationPayload, NotificationUrgency, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};
use uuid::Uuid;

/// A live toast card in the screen-corner overlay stack.
#[derive(Debug, Clone)]
pub struct ActiveToast {
    pub payload: NotificationPayload,
    pub remaining_secs: Option<f32>,
    pub hovered: bool,
    pub dismissing: bool,
    pub slide_x: Spring1D,
    pub opacity: Spring1D,
}

impl ActiveToast {
    pub fn new(payload: NotificationPayload) -> Self {
        let remaining_secs = if payload.urgency == NotificationUrgency::Critical || payload.timeout_ms == 0 {
            None
        } else {
            Some(payload.timeout_ms as f32 / 1000.0)
        };
        let mut slide_x = Spring1D::new(360.0, SpringConfig::SNAPPY);
        slide_x.set_target(0.0);
        let mut opacity = Spring1D::new(0.0, SpringConfig::SNAPPY);
        opacity.set_target(1.0);
        Self {
            payload,
            remaining_secs,
            hovered: false,
            dismissing: false,
            slide_x,
            opacity,
        }
    }

    pub fn begin_dismiss(&mut self) {
        self.dismissing = true;
        self.slide_x.set_target(380.0);
        self.opacity.set_target(0.0);
    }

    pub fn is_finished(&self) -> bool {
        self.dismissing && self.opacity.value < 0.02
    }
}

/// Manages active toast cards with bounded concurrency and smooth 60fps transitions.
#[derive(Debug)]
pub struct ToastStack {
    pub toasts: Vec<ActiveToast>,
    pub max_visible: usize,
}

impl ToastStack {
    pub fn new(max_visible: usize) -> Self {
        Self {
            toasts: Vec::new(),
            max_visible: max_visible.max(1),
        }
    }

    pub fn push(&mut self, payload: NotificationPayload) {
        if self.toasts.len() >= self.max_visible {
            if let Some(idx) = self
                .toasts
                .iter()
                .position(|t| t.payload.urgency != NotificationUrgency::Critical)
            {
                self.toasts.remove(idx);
            } else {
                self.toasts.remove(0);
            }
        }
        self.toasts.push(ActiveToast::new(payload));
    }

    pub fn dismiss(&mut self, id: Uuid) -> bool {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.payload.id == id) {
            t.begin_dismiss();
            return true;
        }
        false
    }

    pub fn set_hovered(&mut self, id: Uuid, hovered: bool) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.payload.id == id) {
            t.hovered = hovered;
        }
    }

    /// Advances toast springs and auto-expiry countdowns, returning dismissed IDs.
    pub fn step(&mut self, dt: f32) -> Vec<Uuid> {
        let mut expired = Vec::new();
        for t in &mut self.toasts {
            if !t.dismissing && !t.hovered {
                if let Some(rem) = &mut t.remaining_secs {
                    *rem = (*rem - dt).max(0.0);
                    if *rem == 0.0 {
                        t.begin_dismiss();
                    }
                }
            }
            t.slide_x.step(dt);
            t.opacity.step(dt);
            if t.is_finished() {
                expired.push(t.payload.id);
            }
        }
        self.toasts.retain(|t| !t.is_finished());
        expired
    }

    pub fn build_tree(&self, theme: &ThemeTokens) -> Option<Widget> {
        if self.toasts.is_empty() {
            return None;
        }
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let error_tint = ColorRGBA::from_hex(&theme.error, 0.25);

        let mut cards = Vec::with_capacity(self.toasts.len());
        for (i, toast) in self.toasts.iter().enumerate() {
            let alpha = toast.opacity.value.clamp(0.0, 1.0);
            let tint = if toast.payload.urgency == NotificationUrgency::Critical {
                Some(error_tint.with_alpha(0.35 * alpha))
            } else {
                None
            };
            cards.push(
                Widget::new(
                    620 + i as u64,
                    WidgetKind::GlassPanel {
                        radii: CornerRadii::CARD,
                        tint_override: tint,
                    },
                )
                .with_style(LayoutStyle {
                    direction: Direction::Column,
                    padding: Edges::all(12.0),
                    gap: 4.0,
                    width: Some(340.0),
                    ..Default::default()
                })
                .with_children(vec![
                    Widget::new(
                        640 + i as u64,
                        WidgetKind::Label {
                            text: format!("{} · {}", toast.payload.app_name, toast.payload.title),
                            font_size: 13.0,
                            color: on_surface.with_alpha(alpha),
                        },
                    ),
                    Widget::new(
                        660 + i as u64,
                        WidgetKind::Label {
                            text: toast.payload.body.clone(),
                            font_size: 12.0,
                            color: on_surface.with_alpha(0.8 * alpha),
                        },
                    ),
                ]),
            );
        }

        Some(
            Widget::new(
                610,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::ZERO,
                    tint_override: Some(ColorRGBA::TRANSPARENT),
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                gap: 8.0,
                width: Some(340.0),
                ..Default::default()
            })
            .with_children(cards),
        )
    }
}

impl Default for ToastStack {
    fn default() -> Self {
        Self::new(4)
    }
}
