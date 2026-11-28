//! Interactive button widget with Primary, Glass, Ghost, and Danger variants
//! and spring-interpolated press scale feedback.

use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::physics::{Spring1D, SpringConfig};
use crate::renderer::batch::GpuDrawBatch;
use crate::widget::InteractiveState;
use crate::widgets::{state_surface_color, StatefulWidget, UiResponse, WidgetContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Glass,
    Primary,
    Ghost,
    Danger,
}

#[derive(Debug, Clone)]
pub struct ButtonWidget {
    pub id: u64,
    pub label: String,
    pub variant: ButtonVariant,
    pub radii: CornerRadii,
    pub state: InteractiveState,
    pub press_scale: Spring1D,
}

impl ButtonWidget {
    pub fn new(id: u64, label: impl Into<String>, variant: ButtonVariant) -> Self {
        Self {
            id,
            label: label.into(),
            variant,
            radii: CornerRadii::PILL,
            state: InteractiveState::Default,
            press_scale: Spring1D::new(1.0, SpringConfig::SNAPPY),
        }
    }

    pub fn set_state(&mut self, state: InteractiveState) -> UiResponse {
        let clicked = self.state == InteractiveState::Active && state == InteractiveState::Hover;
        self.state = state;
        let target_scale = match state {
            InteractiveState::Active => 0.96,
            InteractiveState::Hover | InteractiveState::FocusVisible => 1.02,
            _ => 1.0,
        };
        self.press_scale.set_target(target_scale);
        UiResponse {
            clicked,
            hovered: state == InteractiveState::Hover,
            focused: state == InteractiveState::FocusVisible,
            ..Default::default()
        }
    }
}

impl StatefulWidget for ButtonWidget {
    fn id(&self) -> u64 {
        self.id
    }

    fn update(&mut self, dt: f32) {
        self.press_scale.step(dt);
    }

    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32) {
        let s = self.press_scale.value;
        let w = rect.width * s;
        let h = rect.height * s;
        let scaled = Rect::new(
            rect.x + (rect.width - w) * 0.5,
            rect.y + (rect.height - h) * 0.5,
            w,
            h,
        );
        let bg = match self.variant {
            ButtonVariant::Primary => ColorRGBA::from_hex(&ctx.theme.primary, 0.92),
            ButtonVariant::Danger => ColorRGBA::from_hex(&ctx.theme.error, 0.88),
            ButtonVariant::Ghost => ColorRGBA::TRANSPARENT,
            ButtonVariant::Glass => state_surface_color(ctx.theme, self.state),
        };
        batch.push_quad(scaled, self.radii, bg, 1.0, z);
    }
}
