//! Appearance, Matugen HCT theme, and interactive Liquid Glass shader tuner UI page.

use crate::schema::AppearanceSettings;
use crate::tuner::GlassTuner;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_appearance_page(
    appearance: &AppearanceSettings,
    tuner: &GlassTuner,
    theme: &ThemeTokens,
) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let mut preset_buttons = Vec::new();
    for (idx, p) in GlassTuner::presets().iter().enumerate() {
        let marker = if p.id == tuner.active_preset { "• " } else { "" };
        preset_buttons.push(Widget::new(
            1100 + idx as u64,
            WidgetKind::Button {
                label: format!("{marker}{}", p.label),
                action_id: format!("settings.glass.preset.{}", p.id),
                radii: CornerRadii::PILL,
            },
        ));
    }

    let preview_card = Widget::new(
        1150,
        WidgetKind::GlassPanel {
            radii: CornerRadii::uniform(appearance.glass.corner_radius),
            tint_override: Some(ColorRGBA::new(
                appearance.glass.tint_rgba[0],
                appearance.glass.tint_rgba[1],
                appearance.glass.tint_rgba[2],
                appearance.glass.tint_rgba[3],
            )),
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Column,
        padding: Edges::all(12.0),
        gap: 6.0,
        ..Default::default()
    })
    .with_children(vec![
        Widget::new(
            1151,
            WidgetKind::Label {
                text: format!(
                    "Live Liquid Glass Preview  •  Preset: {}  •  Seed: {}",
                    tuner.active_preset, appearance.seed_hex
                ),
                font_size: 13.5,
                color: primary,
            },
        ),
        Widget::new(
            1152,
            WidgetKind::Label {
                text: format!(
                    "Blur {:.1}px  •  IOR {:.2}  •  Chroma {:.4}  •  Alpha {:.2}  •  Corner {:.0}px  •  Rim {:.2}",
                    appearance.glass.blur_radius,
                    appearance.glass.refraction_ior,
                    appearance.glass.chromatic_offset,
                    appearance.glass.tint_rgba[3],
                    appearance.glass.corner_radius,
                    appearance.glass.specular_rim_rgba[3],
                ),
                font_size: 12.0,
                color: on_surface,
            },
        ),
        Widget::new(
            1153,
            WidgetKind::Label {
                text: format!(
                    "Fonts: {} ({:.1}pt) / {} ({:.1}pt)  •  Variant: {}  •  Contrast: {}",
                    appearance.ui_font_family,
                    appearance.ui_font_size_pt,
                    appearance.mono_font_family,
                    appearance.mono_font_size_pt,
                    appearance.scheme_variant.as_str(),
                    appearance.contrast.as_str(),
                ),
                font_size: 11.5,
                color: muted,
            },
        ),
    ]);

    vec![
        Widget::new(
            1001,
            WidgetKind::Label {
                text: "Appearance & Liquid Glass Shader Tuner".into(),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        preview_card,
        Widget::new(
            1010,
            WidgetKind::Toggle {
                checked: appearance.dark_mode,
                label: "Obsidian Dark Mode".into(),
                action_id: "settings.appearance.dark_mode".into(),
            },
        ),
        Widget::new(
            1011,
            WidgetKind::Toggle {
                checked: appearance.extract_seed_from_wallpaper,
                label: "Auto-extract Matugen HCT seed from wallpaper".into(),
                action_id: "settings.appearance.extract_seed".into(),
            },
        ),
        Widget::new(
            1012,
            WidgetKind::Toggle {
                checked: appearance.reduced_motion,
                label: "Reduced Motion (disable spring physics)".into(),
                action_id: "settings.appearance.reduced_motion".into(),
            },
        ),
        Widget::new(
            1020,
            WidgetKind::Label {
                text: format!("Blur Radius: {:.1} px", appearance.glass.blur_radius),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1021,
            WidgetKind::Slider {
                value: appearance.glass.blur_radius,
                min: 0.0,
                max: 64.0,
                action_id: "settings.glass.blur_radius".into(),
            },
        ),
        Widget::new(
            1022,
            WidgetKind::Label {
                text: format!("Refraction Index (IOR): {:.2}", appearance.glass.refraction_ior),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1023,
            WidgetKind::Slider {
                value: appearance.glass.refraction_ior,
                min: 1.0,
                max: 2.2,
                action_id: "settings.glass.refraction_ior".into(),
            },
        ),
        Widget::new(
            1024,
            WidgetKind::Label {
                text: format!("Surface Tint Alpha: {:.2}", appearance.glass.tint_rgba[3]),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            1025,
            WidgetKind::Slider {
                value: appearance.glass.tint_rgba[3],
                min: 0.15,
                max: 0.95,
                action_id: "settings.glass.tint_alpha".into(),
            },
        ),
        Widget::new(
            1030,
            WidgetKind::GlassPanel {
                radii: CornerRadii::CARD,
                tint_override: None,
            },
        )
        .with_style(LayoutStyle {
            direction: Direction::Row,
            padding: Edges::all(6.0),
            gap: 6.0,
            ..Default::default()
        })
        .with_children(preset_buttons),
        Widget::new(
            1040,
            WidgetKind::Label {
                text: format!(
                    "FurrytiesOS Wallpapers ({})",
                    appearance.wallpaper_dir.display()
                ),
                font_size: 13.0,
                color: on_surface,
            },
        ),
        build_wallpaper_picker_panel(appearance, on_surface, muted),
    ]
}

/// Metadata for a bundled FurrytiesOS static or live-video wallpaper preview card.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WallpaperThumbnail {
    pub path: std::path::PathBuf,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub active: bool,
    pub is_video: bool,
    pub poster_path: Option<std::path::PathBuf>,
    pub badge: Option<String>,
    #[serde(default)]
    pub seed_hex: Option<String>,
}

/// Discovers bundled video (`.mp4`, `.webm`, `.mkv`, `.mov`, `.gif`) and static image
/// (`.png`, `.jpg`, `.webp`) wallpapers from `dir` (falling back to repository
/// `assets/wallpapers` or the built-in system live wallpaper paths), resolving poster
/// thumbnails, curated Matugen HCT seed presets, and dimensions for live preview cards.
pub fn discover_wallpaper_thumbnails(
    dir: &std::path::Path,
    active: Option<&std::path::Path>,
) -> Vec<WallpaperThumbnail> {
    let mut entries = furryties_theme::discover_wallpapers(dir);
    if entries.is_empty() {
        entries = furryties_theme::discover_wallpapers(std::path::Path::new("assets/wallpapers"));
    }
    if entries.is_empty() {
        entries.push(std::path::PathBuf::from(
            furryties_theme::DEFAULT_WALLPAPER_PATH,
        ));
        entries.push(std::path::PathBuf::from(
            furryties_theme::LULU_PASTEL_WALLPAPER_PATH,
        ));
    }

    entries
        .into_iter()
        .map(|path| {
            let is_video = furryties_theme::is_video_wallpaper_ext(&path);
            let builtin = furryties_theme::builtin_live_wallpaper_for_path(&path);
            let poster_path = if is_video {
                if path.is_file() {
                    furryties_theme::resolve_or_extract_video_poster(&path).ok()
                } else {
                    furryties_theme::resolve_builtin_poster_fallback(&path)
                        .or_else(|| builtin.map(|b| std::path::PathBuf::from(b.poster_path)))
                }
            } else {
                None
            };
            // Never pass a raw video file (.mp4/.webm/etc.) to `image::image_dimensions`;
            // video thumbnails strictly inspect their extracted PNG poster image.
            let (width, height) = if is_video {
                poster_path
                    .as_deref()
                    .and_then(|poster| image::image_dimensions(poster).ok())
                    .unwrap_or((0, 0))
            } else if path.is_file() {
                image::image_dimensions(&path).unwrap_or((0, 0))
            } else {
                (0, 0)
            };
            let label = match builtin {
                Some(entry) if entry.id == "furryties-03" => entry.display_name.to_string(),
                _ => path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "default.mp4".into()),
            };
            let is_active = active.map(|a| a == path.as_path()).unwrap_or(false);
            let badge = if is_video {
                Some("LIVE".to_string())
            } else {
                None
            };
            let seed_hex = builtin.and_then(|b| b.seed_hex).map(str::to_string);
            WallpaperThumbnail {
                path,
                label,
                width,
                height,
                active: is_active,
                is_video,
                poster_path,
                badge,
                seed_hex,
            }
        })
        .collect()
}

fn build_wallpaper_picker_panel(
    appearance: &AppearanceSettings,
    on_surface: ColorRGBA,
    muted: ColorRGBA,
) -> Widget {
    let thumbnails =
        discover_wallpaper_thumbnails(&appearance.wallpaper_dir, appearance.wallpaper.as_deref());

    let cards = thumbnails
        .into_iter()
        .enumerate()
        .map(|(idx, thumb)| {
            let base_id = 1200 + (idx as u64) * 4;
            let marker = if thumb.active { "● " } else { "" };
            let badge_prefix = match thumb.badge.as_deref() {
                Some(b) => format!("[{b}] "),
                None => String::new(),
            };
            let base_dims = if thumb.width > 0 && thumb.height > 0 {
                if thumb.is_video {
                    format!("LIVE · {}×{}", thumb.width, thumb.height)
                } else {
                    format!("{}×{}", thumb.width, thumb.height)
                }
            } else if thumb.is_video {
                "LIVE Video".into()
            } else {
                "Bundled".into()
            };
            let dims = match thumb.seed_hex.as_deref() {
                Some(seed) => format!("{base_dims} · {seed}"),
                None => base_dims,
            };
            Widget::new(
                base_id,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::CARD,
                    tint_override: None,
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Column,
                padding: Edges::all(8.0),
                gap: 4.0,
                ..Default::default()
            })
            .with_children(vec![
                Widget::new(
                    base_id + 1,
                    WidgetKind::Label {
                        text: format!("{marker}{badge_prefix}{}", thumb.label),
                        font_size: 12.0,
                        color: on_surface,
                    },
                ),
                Widget::new(
                    base_id + 2,
                    WidgetKind::Label {
                        text: dims,
                        font_size: 10.5,
                        color: muted,
                    },
                ),
                Widget::new(
                    base_id + 3,
                    WidgetKind::Button {
                        label: if thumb.active { "Active".into() } else { "Apply".into() },
                        action_id: format!("settings.wallpaper.select:{}", thumb.path.display()),
                        radii: CornerRadii::PILL,
                    },
                ),
            ])
        })
        .collect();

    Widget::new(
        1041,
        WidgetKind::GlassPanel {
            radii: CornerRadii::CARD,
            tint_override: None,
        },
    )
    .with_style(LayoutStyle {
        direction: Direction::Row,
        padding: Edges::all(8.0),
        gap: 8.0,
        ..Default::default()
    })
    .with_children(cards)
}
