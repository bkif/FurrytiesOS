//! Production-grade stateful Liquid Glass widgets with explicit interactive
//! states (`Default`, `Hover`, `FocusVisible`, `Active`, `Disabled`) and spring physics.

pub mod button;
pub mod chart;
pub mod color_picker;
pub mod command_palette;
pub mod context_menu;
pub mod data_table;
pub mod glass_panel;
pub mod label;
pub mod modal;
pub mod progress;
pub mod scroll_view;
pub mod slider;
pub mod sparkline;
pub mod tabs;
pub mod text_input;
pub mod toast;
pub mod toggle;
pub mod tooltip;
pub mod tree_view;

use crate::math::{ColorRGBA, Rect};
use crate::renderer::batch::GpuDrawBatch;
use crate::widget::InteractiveState;
use furryties_ipc::types::ThemeTokens;

/// Shared context passed to widgets during update and paint passes.
pub struct WidgetContext<'a> {
    pub theme: &'a ThemeTokens,
    pub dt: f32,
    pub dpi_scale: f32,
}

/// Standardized response returned by stateful widgets on interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiResponse {
    pub clicked: bool,
    pub changed: bool,
    pub hovered: bool,
    pub focused: bool,
    pub dismissed: bool,
}

/// Resolves semantic foreground/background colors for a given [`InteractiveState`].
pub fn state_surface_color(theme: &ThemeTokens, state: InteractiveState) -> ColorRGBA {
    match state {
        InteractiveState::Default => ColorRGBA::from_hex(&theme.surface_container, 0.72),
        InteractiveState::Hover => ColorRGBA::from_hex(&theme.primary_container, 0.78),
        InteractiveState::FocusVisible => ColorRGBA::from_hex(&theme.primary_container, 0.88),
        InteractiveState::Active => ColorRGBA::from_hex(&theme.primary, 0.92),
        InteractiveState::Disabled => ColorRGBA::from_hex(&theme.surface_container, 0.35),
    }
}

/// Common trait implemented by stateful `furryties-ui` widgets.
pub trait StatefulWidget {
    fn id(&self) -> u64;
    fn update(&mut self, dt: f32);
    fn paint(&self, rect: Rect, ctx: &WidgetContext<'_>, batch: &mut GpuDrawBatch, z: f32);
}
