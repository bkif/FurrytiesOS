//! Retained/reactive widget tree with explicit interactive states.

use crate::layout::{LayoutNode, LayoutStyle};
use crate::math::{ColorRGBA, CornerRadii, Vec2};

/// Explicit interactive state for every `furryties-ui` widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InteractiveState {
    #[default]
    Default,
    Hover,
    FocusVisible,
    Active,
    Disabled,
}

/// Core widget kinds supported by `furryties-ui`.
#[derive(Debug, Clone)]
pub enum WidgetKind {
    GlassPanel {
        radii: CornerRadii,
        tint_override: Option<ColorRGBA>,
    },
    Label {
        text: String,
        font_size: f32,
        color: ColorRGBA,
    },
    Icon {
        glyph: String,
        size: f32,
        color: ColorRGBA,
    },
    Button {
        label: String,
        action_id: String,
        radii: CornerRadii,
    },
    Slider {
        value: f32,
        min: f32,
        max: f32,
        action_id: String,
    },
    Toggle {
        checked: bool,
        label: String,
        action_id: String,
    },
    ProgressBar {
        fraction: f32,
        color: ColorRGBA,
    },
    Sparkline {
        samples: Vec<f32>,
        color: ColorRGBA,
    },
    ScrollView {
        scroll_offset_y: f32,
    },
    TextInput {
        value: String,
        placeholder: String,
        cursor: usize,
        password: bool,
    },
}

/// A node in the retained widget tree.
#[derive(Debug, Clone)]
pub struct Widget {
    pub id: u64,
    pub kind: WidgetKind,
    pub style: LayoutStyle,
    pub state: InteractiveState,
    pub focusable: bool,
    pub children: Vec<Widget>,
}

impl Widget {
    pub fn new(id: u64, kind: WidgetKind) -> Self {
        let focusable = matches!(
            kind,
            WidgetKind::Button { .. }
                | WidgetKind::Slider { .. }
                | WidgetKind::Toggle { .. }
                | WidgetKind::TextInput { .. }
        );
        Self {
            id,
            kind,
            style: LayoutStyle::default(),
            state: InteractiveState::Default,
            focusable,
            children: Vec::new(),
        }
    }

    pub fn with_style(mut self, style: LayoutStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_children(mut self, children: Vec<Widget>) -> Self {
        self.children = children;
        self
    }

    /// Computes intrinsic size for layout measurement.
    pub fn intrinsic_size(&self) -> Vec2 {
        match &self.kind {
            WidgetKind::GlassPanel { .. } | WidgetKind::ScrollView { .. } => Vec2::ZERO,
            WidgetKind::Label {
                text, font_size, ..
            } => Vec2::new(text.chars().count() as f32 * font_size * 0.56, font_size * 1.35),
            WidgetKind::Icon { size, .. } => Vec2::new(*size, *size),
            WidgetKind::Button { label, .. } => {
                Vec2::new((label.chars().count() as f32 * 8.5 + 24.0).max(64.0), 34.0)
            }
            WidgetKind::Slider { .. } => Vec2::new(160.0, 24.0),
            WidgetKind::Toggle { label, .. } => {
                Vec2::new(label.chars().count() as f32 * 8.0 + 52.0, 28.0)
            }
            WidgetKind::ProgressBar { .. } => Vec2::new(140.0, 8.0),
            WidgetKind::Sparkline { .. } => Vec2::new(96.0, 24.0),
            WidgetKind::TextInput { .. } => Vec2::new(220.0, 36.0),
        }
    }

    /// Converts this widget tree into a [`LayoutNode`] tree for the Flexbox solver.
    pub fn to_layout_node(&self) -> LayoutNode {
        LayoutNode {
            id: self.id,
            style: self.style,
            intrinsic_size: self.intrinsic_size(),
            children: self.children.iter().map(Widget::to_layout_node).collect(),
        }
    }
}
