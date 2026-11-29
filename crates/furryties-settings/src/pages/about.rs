//! About FurrytiesOS system specification, kernel, compositor, and license UI page.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::ColorRGBA;
use furryties_ui::widget::{Widget, WidgetKind};

/// Snapshot of host OS / kernel identity displayed on the About page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemAboutInfo {
    pub os_name: String,
    pub version: String,
    pub kernel_release: String,
    pub hostname: String,
    pub compositor: String,
    pub license_notice: String,
}

impl SystemAboutInfo {
    /// Reads live host kernel & hostname from `/proc/sys/kernel/*` with clean fallback.
    pub fn probe() -> Self {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "linux-zen (unknown)".to_string());
        let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "furryties-workstation".to_string());

        Self {
            os_name: "FurrytiesOS".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            kernel_release: kernel,
            hostname,
            compositor: "furryties-compositor (Wayland / Liquid Glass)".to_string(),
            license_notice: "All Rights Reserved — FurrytiesOS".to_string(),
        }
    }
}

pub fn build_about_page(info: &SystemAboutInfo, theme: &ThemeTokens) -> Vec<Widget> {
    let on_surface = ColorRGBA::from_hex(&theme.on_surface, 1.0);
    let muted = ColorRGBA::from_hex(&theme.on_surface_variant, 1.0);
    let primary = ColorRGBA::from_hex(&theme.primary, 1.0);

    vec![
        Widget::new(
            8001,
            WidgetKind::Label {
                text: format!("{} {}", info.os_name, info.version),
                font_size: 18.0,
                color: primary,
            },
        ),
        Widget::new(
            8002,
            WidgetKind::Label {
                text: format!("Host: {}", info.hostname),
                font_size: 13.0,
                color: on_surface,
            },
        ),
        Widget::new(
            8003,
            WidgetKind::Label {
                text: format!("Kernel: {}", info.kernel_release),
                font_size: 13.0,
                color: on_surface,
            },
        ),
        Widget::new(
            8004,
            WidgetKind::Label {
                text: format!("Compositor: {}", info.compositor),
                font_size: 13.0,
                color: on_surface,
            },
        ),
        Widget::new(
            8005,
            WidgetKind::Label {
                text: "Base: Arch Linux Rolling (ALPM + Btrfs Snapshots + PipeWire + Wayland)".into(),
                font_size: 12.0,
                color: muted,
            },
        ),
        Widget::new(
            8006,
            WidgetKind::Label {
                text: format!("License: {}", info.license_notice),
                font_size: 12.0,
                color: muted,
            },
        ),
    ]
}
