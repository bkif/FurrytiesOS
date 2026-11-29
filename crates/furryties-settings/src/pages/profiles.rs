//! Performance Profiles (Gaming / Dev-AI / Silent), Gaming stack, ZRAM, and Local AI UI page.

use crate::schema::{DevAiSettings, GamingSettings, PowerSettings};
use furryties_ipc::types::{PerformanceProfile, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

pub fn build_profiles_page(
    power: &PowerSettings,
    gaming: &GamingSettings,
    dev_ai: &DevAiSettings,
    theme: &ThemeTokens,
) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    let profiles = [
        (PerformanceProfile::Gaming, "Gaming (performance)"),
        (PerformanceProfile::DevAi, "Dev-AI (schedutil)"),
        (PerformanceProfile::Silent, "Silent (powersave)"),
    ];
    let profile_btns: Vec<Widget> = profiles
        .iter()
        .enumerate()
        .map(|(idx, (prof, label))| {
            let mark = if *prof == power.active_profile { "• " } else { "" };
            Widget::new(
                7100 + idx as u64,
                WidgetKind::Button {
                    label: format!("{mark}{label}"),
                    action_id: format!("settings.power.profile.{prof}"),
                    radii: CornerRadii::PILL,
                },
            )
        })
        .collect();

    vec![
        Widget::new(
            7001,
            WidgetKind::Label {
                text: format!(
                    "System Profiles, Gaming & Local AI  •  Active: {} (Governor: {})",
                    power.active_profile,
                    power.recommended_cpu_governor()
                ),
                font_size: 16.0,
                color: on_surface,
            },
        ),
        Widget::new(
            7010,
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
        .with_children(profile_btns),
        Widget::new(
            7020,
            WidgetKind::Toggle {
                checked: power.zram_enabled,
                label: format!(
                    "Compressed ZRAM Swap ({} @ {:.0}% RAM)",
                    power.zram_algorithm,
                    power.zram_ram_fraction * 100.0
                ),
                action_id: "settings.power.zram".into(),
            },
        ),
        Widget::new(
            7021,
            WidgetKind::Label {
                text: format!(
                    "Battery Longevity Cap: {}%  •  Auto-Silent on Battery: {}",
                    power.battery_charge_limit_pct,
                    if power.auto_silent_on_battery { "ON" } else { "OFF" }
                ),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            7022,
            WidgetKind::Slider {
                value: power.battery_charge_limit_pct as f32,
                min: 50.0,
                max: 100.0,
                action_id: "settings.power.battery_cap".into(),
            },
        ),
        Widget::new(
            7030,
            WidgetKind::Label {
                text: format!(
                    "Gaming Launch Command: {}",
                    gaming.build_launch_prefix()
                ),
                font_size: 12.0,
                color: primary,
            },
        ),
        Widget::new(
            7031,
            WidgetKind::Toggle {
                checked: gaming.gamemode_auto,
                label: format!(
                    "Feral GameMode + {}  (Proton: {})",
                    gaming.mangohud_preset.as_str(),
                    gaming.default_proton_version
                ),
                action_id: "settings.gaming.gamemode".into(),
            },
        ),
        Widget::new(
            7032,
            WidgetKind::Toggle {
                checked: gaming.inhibit_compositor_blur_in_game,
                label: "Inhibit Liquid Glass Blur During Fullscreen Games".into(),
                action_id: "settings.gaming.inhibit_blur".into(),
            },
        ),
        Widget::new(
            7040,
            WidgetKind::Label {
                text: format!(
                    "Local AI Runtime: {}  •  Model: {}  •  Ctx: {} tok  •  GPU Offload: {}%",
                    dev_ai.ollama_endpoint(),
                    dev_ai.default_ai_model,
                    dev_ai.ai_context_tokens,
                    dev_ai.ai_gpu_offload_pct
                ),
                font_size: 12.0,
                color: on_surface,
            },
        ),
        Widget::new(
            7041,
            WidgetKind::Toggle {
                checked: dev_ai.ai_require_tool_confirmation,
                label: "Require Explicit User Approval Before AI System Tool Execution".into(),
                action_id: "settings.dev_ai.require_confirm".into(),
            },
        ),
        Widget::new(
            7042,
            WidgetKind::Toggle {
                checked: dev_ai.rust_use_mold_linker,
                label: format!(
                    "Developer Stack: mold linker + sccache ({}) + {}",
                    if dev_ai.rust_sccache_enabled { "ON" } else { "OFF" },
                    dev_ai.container_runtime
                ),
                action_id: "settings.dev_ai.mold".into(),
            },
        ),
    ]
}
