//! OpenGL ES 3.0+ batched draw list generator for `furryties-ui`.

use crate::layout::LayoutResult;
use crate::math::{ColorRGBA, CornerRadii, Rect};
use crate::widget::{InteractiveState, Widget, WidgetKind};
use furryties_ipc::types::{LiquidGlassUniforms, ThemeTokens};

/// A single GPU draw command emitted by the batch renderer.
#[derive(Debug, Clone)]
pub enum DrawCommand {
    GlassPanel {
        rect: Rect,
        radii: CornerRadii,
        uniforms: LiquidGlassUniforms,
    },
    SolidRect {
        rect: Rect,
        radii: CornerRadii,
        color: ColorRGBA,
    },
    Text {
        rect: Rect,
        text: String,
        font_size: f32,
        color: ColorRGBA,
    },
    Sparkline {
        rect: Rect,
        samples: Vec<f32>,
        color: ColorRGBA,
    },
}

/// Collects batched [`DrawCommand`]s for a frame from a laid-out widget tree.
#[derive(Debug, Default)]
pub struct RenderBatch {
    pub commands: Vec<DrawCommand>,
}

impl RenderBatch {
    pub fn new() -> Self {
        Self {
            commands: Vec::with_capacity(64),
        }
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    /// Walks `widget` and `layout` in paint order, emitting GPU draw commands.
    pub fn emit_tree(&mut self, widget: &Widget, layout: &LayoutResult, theme: &ThemeTokens) {
        let rect = layout.rect;
        match &widget.kind {
            WidgetKind::GlassPanel {
                radii,
                tint_override,
            } => {
                let mut uniforms = theme.glass;
                if let Some(tint) = tint_override {
                    uniforms.tint_rgba = tint.to_array();
                }
                uniforms.corner_radius = radii.top_left;
                self.commands.push(DrawCommand::GlassPanel {
                    rect,
                    radii: *radii,
                    uniforms,
                });
            }
            WidgetKind::Label {
                text,
                font_size,
                color,
            } => {
                self.commands.push(DrawCommand::Text {
                    rect,
                    text: text.clone(),
                    font_size: *font_size,
                    color: *color,
                });
            }
            WidgetKind::Icon { glyph, size, color } => {
                self.commands.push(DrawCommand::Text {
                    rect,
                    text: glyph.clone(),
                    font_size: *size,
                    color: *color,
                });
            }
            WidgetKind::Button { label, radii, .. } => {
                let bg = match widget.state {
                    InteractiveState::Active => ColorRGBA::from_hex(&theme.primary, 0.90),
                    InteractiveState::Hover | InteractiveState::FocusVisible => {
                        ColorRGBA::from_hex(&theme.primary_container, 0.85)
                    }
                    InteractiveState::Disabled => ColorRGBA::from_hex(&theme.surface_container, 0.35),
                    InteractiveState::Default => ColorRGBA::from_hex(&theme.surface_container, 0.72),
                };
                self.commands.push(DrawCommand::SolidRect {
                    rect,
                    radii: *radii,
                    color: bg,
                });
                self.commands.push(DrawCommand::Text {
                    rect: rect.inset(6.0),
                    text: label.clone(),
                    font_size: 13.5,
                    color: ColorRGBA::from_hex(&theme.on_surface, 1.0),
                });
            }
            WidgetKind::Slider {
                value, min, max, ..
            } => {
                let frac = ((*value - *min) / (*max - *min).max(1e-4)).clamp(0.0, 1.0);
                let track = Rect::new(rect.x, rect.y + rect.height * 0.4, rect.width, 6.0);
                self.commands.push(DrawCommand::SolidRect {
                    rect: track,
                    radii: CornerRadii::PILL,
                    color: ColorRGBA::from_hex(&theme.surface_container, 0.8),
                });
                let fill = Rect::new(track.x, track.y, track.width * frac, track.height);
                self.commands.push(DrawCommand::SolidRect {
                    rect: fill,
                    radii: CornerRadii::PILL,
                    color: ColorRGBA::from_hex(&theme.primary, 1.0),
                });
            }
            WidgetKind::Toggle { checked, label, .. } => {
                let pill_color = if *checked {
                    ColorRGBA::from_hex(&theme.primary, 1.0)
                } else {
                    ColorRGBA::from_hex(&theme.outline, 0.6)
                };
                self.commands.push(DrawCommand::SolidRect {
                    rect: Rect::new(rect.x, rect.y + 4.0, 38.0, 20.0),
                    radii: CornerRadii::PILL,
                    color: pill_color,
                });
                self.commands.push(DrawCommand::Text {
                    rect: Rect::new(rect.x + 46.0, rect.y + 4.0, (rect.width - 46.0).max(0.0), 20.0),
                    text: label.clone(),
                    font_size: 13.0,
                    color: ColorRGBA::from_hex(&theme.on_surface, 1.0),
                });
            }
            WidgetKind::ProgressBar { fraction, color } => {
                self.commands.push(DrawCommand::SolidRect {
                    rect,
                    radii: CornerRadii::PILL,
                    color: ColorRGBA::from_hex(&theme.surface_container, 0.7),
                });
                self.commands.push(DrawCommand::SolidRect {
                    rect: Rect::new(rect.x, rect.y, rect.width * fraction.clamp(0.0, 1.0), rect.height),
                    radii: CornerRadii::PILL,
                    color: *color,
                });
            }
            WidgetKind::Sparkline { samples, color } => {
                self.commands.push(DrawCommand::Sparkline {
                    rect,
                    samples: samples.clone(),
                    color: *color,
                });
            }
            WidgetKind::ScrollView { .. } => {}
            WidgetKind::TextInput {
                value,
                placeholder,
                password,
                ..
            } => {
                self.commands.push(DrawCommand::SolidRect {
                    rect,
                    radii: CornerRadii::uniform(10.0),
                    color: ColorRGBA::from_hex(&theme.surface_container, 0.82),
                });
                let display = if value.is_empty() {
                    placeholder.clone()
                } else if *password {
                    "•".repeat(value.chars().count())
                } else {
                    value.clone()
                };
                self.commands.push(DrawCommand::Text {
                    rect: rect.inset(8.0),
                    text: display,
                    font_size: 14.0,
                    color: ColorRGBA::from_hex(&theme.on_surface, if value.is_empty() { 0.55 } else { 1.0 }),
                });
            }
        }

        for (child, child_layout) in widget.children.iter().zip(layout.children.iter()) {
            self.emit_tree(child, child_layout, theme);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::compute_layout;

    #[test]
    fn emits_draw_commands_for_panel_and_button() {
        let tree = Widget::new(
            1,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_children(vec![Widget::new(
            2,
            WidgetKind::Button {
                label: "Apply".into(),
                action_id: "apply".into(),
                radii: CornerRadii::PILL,
            },
        )]);

        let layout = compute_layout(&tree.to_layout_node(), Rect::new(0.0, 0.0, 320.0, 200.0));
        let mut batch = RenderBatch::new();
        batch.emit_tree(&tree, &layout, &ThemeTokens::default());
        assert!(batch.commands.len() >= 3);
    }
}
