//! Material You 3 & Liquid Glass live tuning sub-panel inside the Control Center
//! drawer emitting `ApplyTheme` and `SetGlassParams` IPC requests.

use furryties_ipc::app_types::GlassParamsUpdate;
use furryties_ipc::protocol::Request;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Curated FurrytiesOS Material You 3 accent seed presets.
#[derive(Debug, Clone, Copy)]
pub struct SeedPreset {
    pub name: &'static str,
    pub hex: &'static str,
}

pub const SEED_PRESETS: [SeedPreset; 6] = [
    SeedPreset { name: "Furryties Violet", hex: "#6750A4" },
    SeedPreset { name: "Alpine Cyan", hex: "#006A78" },
    SeedPreset { name: "Emerald Pine", hex: "#1B6D43" },
    SeedPreset { name: "Solar Amber", hex: "#9E5C00" },
    SeedPreset { name: "Crimson Quartz", hex: "#A8324A" },
    SeedPreset { name: "Glacier Slate", hex: "#435E91" },
];

/// Live theme and Liquid Glass tuning panel state.
#[derive(Debug, Default)]
pub struct ThemePanel {
    pub expanded: bool,
}

impl ThemePanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn preset_request(hex: &str, dark_mode: bool) -> Request {
        Request::ApplyTheme {
            wallpaper: None,
            seed_hex: Some(hex.to_string()),
            dark_mode,
        }
    }

    pub fn toggle_dark_mode_request(theme: &ThemeTokens) -> Request {
        Request::ApplyTheme {
            wallpaper: theme.wallpaper.clone(),
            seed_hex: Some(theme.seed_hex.clone()),
            dark_mode: !theme.dark_mode,
        }
    }

    pub fn blur_patch_request(blur_radius: f32) -> Request {
        Request::SetGlassParams(GlassParamsUpdate {
            blur_radius: Some(blur_radius.clamp(0.0, 48.0)),
            refraction_ior: None,
            chromatic_offset: None,
            tint_alpha: None,
            corner_radius: None,
            rim_intensity: None,
            noise_grain: None,
        })
    }

    pub fn ior_patch_request(refraction_ior: f32) -> Request {
        Request::SetGlassParams(GlassParamsUpdate {
            blur_radius: None,
            refraction_ior: Some(refraction_ior.clamp(1.0, 2.0)),
            chromatic_offset: None,
            tint_alpha: None,
            corner_radius: None,
            rim_intensity: None,
            noise_grain: None,
        })
    }

    pub fn build_widget(&self, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let mut children = vec![Widget::new(
            590,
            WidgetKind::Toggle {
                checked: theme.dark_mode,
                label: if theme.dark_mode {
                    "Dark Mode (Matugen HCT)".into()
                } else {
                    "Light Mode (Matugen HCT)".into()
                },
                action_id: "theme:toggle_dark".into(),
            },
        )];

        if self.expanded {
            let mut swatches = Vec::with_capacity(SEED_PRESETS.len());
            for (idx, preset) in SEED_PRESETS.iter().enumerate() {
                swatches.push(Widget::new(
                    591 + idx as u64,
                    WidgetKind::Button {
                        label: preset.name.into(),
                        action_id: format!("theme:seed:{}", preset.hex),
                        radii: CornerRadii::PILL,
                    },
                ));
            }
            children.push(
                Widget::new(
                    598,
                    WidgetKind::GlassPanel {
                        radii: CornerRadii::CARD,
                        tint_override: Some(ColorRGBA::TRANSPARENT),
                    },
                )
                .with_style(LayoutStyle {
                    direction: Direction::Row,
                    gap: 4.0,
                    ..Default::default()
                })
                .with_children(swatches),
            );
            children.push(Widget::new(
                600,
                WidgetKind::Label {
                    text: format!(
                        "Liquid Glass · Blur {:.0}px · IOR {:.2}",
                        theme.glass.blur_radius, theme.glass.refraction_ior
                    ),
                    font_size: 11.5,
                    color: on_surface.with_alpha(0.8),
                },
            ));
            children.push(Widget::new(
                601,
                WidgetKind::Slider {
                    value: theme.glass.blur_radius,
                    min: 0.0,
                    max: 40.0,
                    action_id: "theme:glass_blur".into(),
                },
            ));
        }

        Widget::new(
            589,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Column,
            padding: Edges::all(10.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(children)
    }
}
