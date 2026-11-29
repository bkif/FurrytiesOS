//! Performance profile selector panel (`Gaming`, `Dev-IA`, `Silent`) inside
//! the Control Center drawer with hardware tuning summaries.

use furryties_ipc::protocol::Request;
use furryties_ipc::types::{PerformanceProfile, ThemeTokens};
use furryties_ui::layout::{Direction, Edges, LayoutStyle};
use furryties_ui::math::{ColorRGBA, CornerRadii};
use furryties_ui::widget::{Widget, WidgetKind};

/// Metadata describing what `furrytiesd` applies for each performance profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileDescriptor {
    pub profile: PerformanceProfile,
    pub title: &'static str,
    pub summary: &'static str,
    pub governor: &'static str,
    pub vrr_enabled: bool,
}

pub const PROFILE_DESCRIPTORS: [ProfileDescriptor; 3] = [
    ProfileDescriptor {
        profile: PerformanceProfile::Gaming,
        title: "Gaming",
        summary: "Performance governor · Max GPU boost · Adaptive VRR",
        governor: "performance",
        vrr_enabled: true,
    },
    ProfileDescriptor {
        profile: PerformanceProfile::DevAi,
        title: "Dev-IA",
        summary: "Balanced boost · Local LLM VRAM priority · Low jitter",
        governor: "schedutil",
        vrr_enabled: false,
    },
    ProfileDescriptor {
        profile: PerformanceProfile::Silent,
        title: "Silent",
        summary: "Powersave governor · Quiet acoustic curve · Low TDP",
        governor: "powersave",
        vrr_enabled: false,
    },
];

/// Performance profile selector panel.
#[derive(Debug, Default)]
pub struct ProfilePanel {
    pub last_transition_error: Option<String>,
}

impl ProfilePanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn descriptor(profile: PerformanceProfile) -> ProfileDescriptor {
        PROFILE_DESCRIPTORS
            .iter()
            .copied()
            .find(|d| d.profile == profile)
            .unwrap_or(PROFILE_DESCRIPTORS[1])
    }

    pub fn select_request(profile: PerformanceProfile) -> Request {
        Request::SetProfile(profile)
    }

    pub fn build_widget(&self, active: PerformanceProfile, theme: &ThemeTokens) -> Widget {
        let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
        let desc = Self::descriptor(active);

        let mut buttons = Vec::with_capacity(3);
        for (idx, item) in PROFILE_DESCRIPTORS.iter().enumerate() {
            let label = if item.profile == active {
                format!("{} ★", item.title)
            } else {
                item.title.to_string()
            };
            buttons.push(Widget::new(
                581 + idx as u64,
                WidgetKind::Button {
                    label,
                    action_id: format!("profile:{}", item.profile),
                    radii: CornerRadii::PILL,
                },
            ));
        }

        let mut children = vec![
            Widget::new(
                580,
                WidgetKind::GlassPanel {
                    radii: CornerRadii::PILL,
                    tint_override: Some(ColorRGBA::TRANSPARENT),
                },
            )
            .with_style(LayoutStyle {
                direction: Direction::Row,
                gap: 6.0,
                ..Default::default()
            })
            .with_children(buttons),
            Widget::new(
                585,
                WidgetKind::Label {
                    text: desc.summary.into(),
                    font_size: 11.5,
                    color: on_surface.with_alpha(0.78),
                },
            ),
        ];

        if let Some(err) = &self.last_transition_error {
            children.push(Widget::new(
                586,
                WidgetKind::Label {
                    text: err.clone(),
                    font_size: 11.0,
                    color: ColorRGBA::from_hex(&theme.error, 1.0),
                },
            ));
        }

        Widget::new(
            579,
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
