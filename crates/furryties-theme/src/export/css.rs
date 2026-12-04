//! CSS3 custom-property and Liquid Glass backdrop stylesheet exporter.

use crate::glass::compute_glass_uniforms;
use crate::palette::ThemeScheme;
use std::fmt::Write;

/// Exports complete CSS custom properties (`:root`) for FurrytiesOS web views,
/// shell panels, and documentation portals, including Liquid Glass optical tokens.
pub fn export_css(scheme: &ThemeScheme) -> String {
    let t = &scheme.tokens;
    let glass = compute_glass_uniforms(scheme);
    let mut out = String::with_capacity(4096);

    let _ = writeln!(
        out,
        "/* FurrytiesOS Matugen HCT Theme (seed: {}, variant: {}, dark: {}) */",
        scheme.seed.to_hex(),
        scheme.variant,
        scheme.dark_mode
    );
    let _ = writeln!(out, ":root {{");
    let _ = writeln!(
        out,
        "  color-scheme: {};",
        if scheme.dark_mode { "dark" } else { "light" }
    );

    let pairs: [(&str, String); 36] = [
        ("primary", t.primary.to_hex()),
        ("on-primary", t.on_primary.to_hex()),
        ("primary-container", t.primary_container.to_hex()),
        ("on-primary-container", t.on_primary_container.to_hex()),
        ("inverse-primary", t.inverse_primary.to_hex()),
        ("secondary", t.secondary.to_hex()),
        ("on-secondary", t.on_secondary.to_hex()),
        ("secondary-container", t.secondary_container.to_hex()),
        ("on-secondary-container", t.on_secondary_container.to_hex()),
        ("tertiary", t.tertiary.to_hex()),
        ("on-tertiary", t.on_tertiary.to_hex()),
        ("tertiary-container", t.tertiary_container.to_hex()),
        ("on-tertiary-container", t.on_tertiary_container.to_hex()),
        ("error", t.error.to_hex()),
        ("on-error", t.on_error.to_hex()),
        ("error-container", t.error_container.to_hex()),
        ("on-error-container", t.on_error_container.to_hex()),
        ("background", t.background.to_hex()),
        ("on-background", t.on_background.to_hex()),
        ("surface", t.surface.to_hex()),
        ("surface-dim", t.surface_dim.to_hex()),
        ("surface-bright", t.surface_bright.to_hex()),
        (
            "surface-container-lowest",
            t.surface_container_lowest.to_hex(),
        ),
        ("surface-container-low", t.surface_container_low.to_hex()),
        ("surface-container", t.surface_container.to_hex()),
        ("surface-container-high", t.surface_container_high.to_hex()),
        (
            "surface-container-highest",
            t.surface_container_highest.to_hex(),
        ),
        ("on-surface", t.on_surface.to_hex()),
        ("on-surface-variant", t.on_surface_variant.to_hex()),
        ("inverse-surface", t.inverse_surface.to_hex()),
        ("inverse-on-surface", t.inverse_on_surface.to_hex()),
        ("outline", t.outline.to_hex()),
        ("outline-variant", t.outline_variant.to_hex()),
        ("success", t.success.to_hex()),
        ("warning", t.warning.to_hex()),
        ("info", t.info.to_hex()),
    ];

    for (name, hex) in pairs {
        let _ = writeln!(out, "  --furryties-{name}: {hex};");
    }

    let _ = writeln!(
        out,
        "  --furryties-glass-tint: rgba({}, {}, {}, {:.3});",
        (glass.tint_rgba[0] * 255.0).round() as u8,
        (glass.tint_rgba[1] * 255.0).round() as u8,
        (glass.tint_rgba[2] * 255.0).round() as u8,
        glass.tint_rgba[3]
    );
    let _ = writeln!(
        out,
        "  --furryties-glass-rim: rgba({}, {}, {}, {:.3});",
        (glass.specular_rim_rgba[0] * 255.0).round() as u8,
        (glass.specular_rim_rgba[1] * 255.0).round() as u8,
        (glass.specular_rim_rgba[2] * 255.0).round() as u8,
        glass.specular_rim_rgba[3]
    );
    let _ = writeln!(
        out,
        "  --furryties-glass-shadow: rgba({}, {}, {}, {:.3});",
        (glass.shadow_rgba[0] * 255.0).round() as u8,
        (glass.shadow_rgba[1] * 255.0).round() as u8,
        (glass.shadow_rgba[2] * 255.0).round() as u8,
        glass.shadow_rgba[3]
    );
    let _ = writeln!(out, "  --furryties-glass-blur: {:.1}px;", glass.blur_radius);
    let _ = writeln!(out, "  --furryties-glass-ior: {:.3};", glass.refraction_ior);
    let _ = writeln!(
        out,
        "  --furryties-glass-radius: {:.1}px;",
        glass.corner_radius
    );

    let _ = writeln!(out, "  --furryties-glass-rim-bright: rgba(255, 255, 255, 0.28);");
    let _ = writeln!(out, "  --furryties-glass-rim-soft: rgba(255, 255, 255, 0.08);");
    let _ = writeln!(out, "  --furryties-glass-sheen: linear-gradient(155deg, rgba(255, 255, 255, 0.16) 0%, rgba(255, 255, 255, 0.03) 42%, rgba(255, 255, 255, 0.00) 100%);");

    for (idx, color) in scheme.ansi_16.iter().enumerate() {
        let _ = writeln!(out, "  --furryties-ansi-{idx}: {};", color.to_hex());
    }

    let _ = writeln!(out, "}}");
    let _ = writeln!(
        out,
        "\n.furryties-glass-surface {{\n  background: var(--furryties-glass-sheen), var(--furryties-glass-tint);\n  backdrop-filter: blur(var(--furryties-glass-blur)) saturate(1.35) contrast(1.04);\n  -webkit-backdrop-filter: blur(var(--furryties-glass-blur)) saturate(1.35) contrast(1.04);\n  border: 1px solid var(--furryties-glass-rim-soft);\n  border-top-color: var(--furryties-glass-rim-bright);\n  border-left-color: var(--furryties-glass-rim-bright);\n  border-radius: var(--furryties-glass-radius);\n  box-shadow:\n    inset 0 1px 0 rgba(255, 255, 255, 0.24),\n    inset 1px 0 0 rgba(255, 255, 255, 0.14),\n    0 18px 42px var(--furryties-glass-shadow);\n  transition: background 180ms cubic-bezier(0.22, 1, 0.36, 1), border-color 180ms ease, box-shadow 180ms ease;\n}}\n\n.furryties-glass-surface:hover {{\n  border-top-color: rgba(255, 255, 255, 0.38);\n  border-left-color: rgba(255, 255, 255, 0.32);\n  box-shadow:\n    inset 0 1px 0 rgba(255, 255, 255, 0.32),\n    inset 1px 0 0 rgba(255, 255, 255, 0.20),\n    0 20px 46px var(--furryties-glass-shadow);\n}}\n\n.furryties-glass-surface:focus-visible {{\n  outline: 1px solid var(--furryties-primary);\n  outline-offset: 2px;\n}}"
    );
    out
}

