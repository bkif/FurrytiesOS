//! Smart-positioning Liquid Glass tooltip & popover controller with hover delay,
//! collision-flipping placement solver, and spring fade-in.

use crate::math::{CornerRadii, Rect, Vec2};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widgets::{StatefulWidget, WidgetContext};

/// Preferred placement of a tooltip relative to its anchor rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TooltipPlacement {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl TooltipPlacement {
    pub const fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Active tooltip request tracked by [`TooltipController`].
#[derive(Debug, Clone)]
pub struct TooltipRequest {
    pub target_id: u64,
    pub text: String,
    pub shortcut: Option<String>,
    pub anchor_rect: Rect,
    pub preferred: TooltipPlacement,
}

/// Manages hover delay, viewport collision flipping, and animated opacity for tooltips.
#[derive(Debug, Clone)]
pub struct TooltipController {
    pub id: u64,
    pub show_delay_secs: f32,
    pub offset_px: f32,
    pub active: Option<TooltipRequest>,
    hover_elapsed: f32,
    opacity: Spring1D,
}

impl TooltipController {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            show_delay_secs: 0.42,
            offset_px: 8.0,
            active: None,
            hover_elapsed: 0.0,
            opacity: Spring1D::new(0.0, SpringConfig::SNAPPY),
        }
    }

    pub fn hover(&mut self, request: TooltipRequest) {
        let same_target = self
            .active
            .as_ref()
            .is_some_and(|cur| cur.target_id == request.target_id);
        if !same_target {
            self.hover_elapsed = 0.0;
            self.opacity.set_target(0.0);
        }
        self.active = Some(request);
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.hover_elapsed = 0.0;
        self.opacity.set_target(0.0);
    }

    pub fn is_visible(&self) -> bool {
        self.opacity.value > 0.02 && self.active.is_some()
    }

    /// Solves final screen rectangle for `req`, automatically flipping placement if
    /// the preferred side overflows `viewport`.
    pub fn solve_rect(&self, req: &TooltipRequest, viewport: Rect) -> (Rect, TooltipPlacement) {
        let chars = req.text.chars().count()
            + req.shortcut.as_ref().map(|s| s.len() + 3).unwrap_or(0);
        let w = (chars as f32 * 7.2 + 20.0).clamp(48.0, 320.0);
        let h = 28.0;

        let try_place = |placement: TooltipPlacement| -> Rect {
            match placement {
                TooltipPlacement::Top => Rect::new(
                    req.anchor_rect.x + (req.anchor_rect.width - w) * 0.5,
                    req.anchor_rect.y - h - self.offset_px,
                    w,
                    h,
                ),
                TooltipPlacement::Bottom => Rect::new(
                    req.anchor_rect.x + (req.anchor_rect.width - w) * 0.5,
                    req.anchor_rect.y + req.anchor_rect.height + self.offset_px,
                    w,
                    h,
                ),
                TooltipPlacement::Left => Rect::new(
                    req.anchor_rect.x - w - self.offset_px,
                    req.anchor_rect.y + (req.anchor_rect.height - h) * 0.5,
                    w,
                    h,
                ),
                TooltipPlacement::Right => Rect::new(
                    req.anchor_rect.x + req.anchor_rect.width + self.offset_px,
                    req.anchor_rect.y + (req.anchor_rect.height - h) * 0.5,
                    w,
                    h,
                ),
            }
        };

        let fits = |r: Rect| -> bool {
            r.x >= viewport.x + 4.0
                && r.y >= viewport.y + 4.0
                && r.x + r.width <= viewport.x + viewport.width - 4.0
                && r.y + r.height <= viewport.y + viewport.height - 4.0
        };

        let primary = try_place(req.preferred);
        let (mut chosen, placement) = if fits(primary) {
            (primary, req.preferred)
        } else {
            let flipped_dir = req.preferred.opposite();
            let flipped = try_place(flipped_dir);
            if fits(flipped) {
                (flipped, flipped_dir)
            } else {
                (primary, req.preferred)
            }
        };

        // Clamp within viewport safe margin
        chosen.x = chosen
            .x
            .clamp(viewport.x + 4.0, (viewport.x + viewport.width - chosen.width - 4.0).max(viewport.x + 4.0));
        chosen.y = chosen
            .y
            .clamp(viewport.y + 4.0, (viewport.y + viewport.height - chosen.height - 4.0).max(viewport.y + 4.0));
        (chosen, placement)
    }

    pub fn anchor_center(&self) -> Option<Vec2> {
        self.active.as_ref().map(|r| r.anchor_rect.center())
    }
}

impl StatefulWidget for TooltipController {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        if self.active.is_some() {
            self.hover_elapsed += dt;
            if self.hover_elapsed >= self.show_delay_secs {
                self.opacity.set_target(1.0);
            }
        }
        self.opacity.step(dt);
    }

    fn paint(&self, viewport: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let Some(req) = self.active.as_ref() else {
            return;
        };
        let alpha = self.opacity.value.clamp(0.0, 1.0);
        if alpha <= 0.02 {
            return;
        }
        let (rect, _) = self.solve_rect(req, viewport);
        let mut glass = ctx.theme.glass;
        glass.tint_rgba[3] *= alpha;
        glass.specular_rim_rgba[3] *= alpha;
        batch.push_glass(rect, CornerRadii::uniform(8.0), glass, z);
    }
}
