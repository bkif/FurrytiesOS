//! Floating Liquid Glass On-Screen Display (OSD) capsule for volume, microphone
//! mute, display brightness, keyboard backlight, CapsLock, and performance profile
//! transitions with smooth spring entrance and auto-fade.

use furryties_ipc::types::{PerformanceProfile, ThemeTokens};
use furryties_ui::layout::{AlignItems, Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::physics::{Spring1D, SpringConfig};
use furryties_ui::widget::{Widget, WidgetKind};

/// Kind of hardware/session event displayed in the OSD pill.
#[derive(Debug, Clone, PartialEq)]
pub enum OsdKind {
    Volume { level: f32, muted: bool },
    Microphone { level: f32, muted: bool },
    Brightness { level: f32 },
    KeyboardBacklight { level: f32 },
    CapsLock { active: bool },
    PerformanceProfile(PerformanceProfile),
    Keymap { layout: String, variant: String },
}

impl OsdKind {
    pub fn title(&self) -> String {
        match self {
            Self::Volume { muted: true, .. } => "Volume Muted".into(),
            Self::Volume { level, .. } => format!("Volume {}%", (level * 100.0).round() as u32),
            Self::Microphone { muted: true, .. } => "Mic Muted".into(),
            Self::Microphone { level, .. } => format!("Mic {}%", (level * 100.0).round() as u32),
            Self::Brightness { level } => format!("Brightness {}%", (level * 100.0).round() as u32),
            Self::KeyboardBacklight { level } => {
                format!("Keyboard {}%", (level * 100.0).round() as u32)
            }
            Self::CapsLock { active: true } => "Caps Lock ON".into(),
            Self::CapsLock { active: false } => "Caps Lock OFF".into(),
            Self::PerformanceProfile(p) => format!("Profile: {p}"),
            Self::Keymap { layout, variant } => {
                if variant.is_empty() {
                    format!("Keymap: {layout}")
                } else {
                    format!("Keymap: {layout}({variant})")
                }
            }
        }
    }

    /// Returns a normalized progress bar value in `0.0..=1.0`, if applicable.
    pub fn meter_ratio(&self) -> Option<f32> {
        match self {
            Self::Volume { level, muted } => Some(if *muted { 0.0 } else { (level / 1.5).clamp(0.0, 1.0) }),
            Self::Microphone { level, muted } => Some(if *muted { 0.0 } else { level.clamp(0.0, 1.0) }),
            Self::Brightness { level } | Self::KeyboardBacklight { level } => {
                Some(level.clamp(0.0, 1.0))
            }
            _ => None,
        }
    }

    pub fn is_overdrive(&self) -> bool {
        matches!(self, Self::Volume { level, muted: false } if *level > 1.0)
    }
}

/// Animated OSD pill controller.
#[derive(Debug)]
pub struct OsdOverlay {
    pub current: Option<OsdKind>,
    pub remaining_secs: f32,
    pub opacity: Spring1D,
    pub meter_spring: Spring1D,
    pub display_duration_secs: f32,
}

impl OsdOverlay {
    pub fn new() -> Self {
        Self {
            current: None,
            remaining_secs: 0.0,
            opacity: Spring1D::new(0.0, SpringConfig::SNAPPY),
            meter_spring: Spring1D::new(0.0, SpringConfig::SNAPPY),
            display_duration_secs: 1.8,
        }
    }

    pub fn trigger(&mut self, kind: OsdKind) {
        if let Some(ratio) = kind.meter_ratio() {
            self.meter_spring.set_target(ratio);
        }
        self.current = Some(kind);
        self.remaining_secs = self.display_duration_secs;
        self.opacity.set_target(1.0);
    }

    pub fn step(&mut self, dt: f32) {
        if self.remaining_secs > 0.0 {
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
            if self.remaining_secs == 0.0 {
                self.opacity.set_target(0.0);
            }
        }
        self.opacity.step(dt);
        self.meter_spring.step(dt);
        if self.opacity.value < 0.01 && self.remaining_secs == 0.0 {
            self.current = None;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.current.is_some() && self.opacity.value > 0.01
    }

    pub fn build_tree(&self, theme: &ThemeTokens) -> Option<Widget> {
        let kind = self.current.as_ref()?;
        if !self.is_visible() {
            return None;
        }
        let alpha = self.opacity.value.clamp(0.0, 1.0);
        let text_color = if kind.is_overdrive() {
            ColorRGBA::from_hex(&theme.error, alpha)
        } else {
            ColorRGBA::from_hex(&theme.on_surface, alpha)
        };

        let mut children = vec![Widget::new(
            801,
            WidgetKind::Label {
                text: kind.title(),
                font_size: 13.5,
                color: text_color,
            },
        )];

        if kind.meter_ratio().is_some() {
            children.push(Widget::new(
                802,
                WidgetKind::Slider {
                    value: self.meter_spring.value.clamp(0.0, 1.0),
                    min: 0.0,
                    max: 1.0,
                    action_id: "osd:meter".into(),
                },
            ));
        }

        Some(
            Widget::new(
                800,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::PILL,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Row,
                padding: Edges::symmetric(18.0, 10.0),
                gap: 12.0,
                align_items: AlignItems::Center,
                width: Some(260.0),
                height: Some(46.0),
                ..Default::default()
            })
            .with_children(children),
        )
    }
}

impl Default for OsdOverlay {
    fn default() -> Self {
        Self::new()
    }
}
