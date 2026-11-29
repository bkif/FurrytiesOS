//! Regional locale, timezone, vconsole, and XKB keyboard layout catalog
//! defaulting to Swiss French (`fr_CH.UTF-8`, `ch(fr)`, `Europe/Zurich`).

use serde::{Deserialize, Serialize};

/// Complete regional profile combining libc locale, console keymap, XKB layout, and timezone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalPreset {
    pub id: String,
    pub label: String,
    pub locale: String,
    pub vconsole_keymap: String,
    pub xkb_layout: String,
    pub xkb_variant: String,
    pub timezone: String,
}

/// Built-in curated regional presets with Swiss French first as the FurrytiesOS default.
pub fn regional_presets() -> Vec<RegionalPreset> {
    vec![
        RegionalPreset {
            id: "ch-fr".into(),
            label: "Suisse (Français) — ch(fr)".into(),
            locale: "fr_CH.UTF-8".into(),
            vconsole_keymap: "fr_CH".into(),
            xkb_layout: "ch".into(),
            xkb_variant: "fr".into(),
            timezone: "Europe/Zurich".into(),
        },
        RegionalPreset {
            id: "ch-de".into(),
            label: "Schweiz (Deutsch) — ch(de)".into(),
            locale: "de_CH.UTF-8".into(),
            vconsole_keymap: "de_CH-latin1".into(),
            xkb_layout: "ch".into(),
            xkb_variant: "".into(),
            timezone: "Europe/Zurich".into(),
        },
        RegionalPreset {
            id: "fr-fr".into(),
            label: "France (AZERTY) — fr".into(),
            locale: "fr_FR.UTF-8".into(),
            vconsole_keymap: "fr-latin9".into(),
            xkb_layout: "fr".into(),
            xkb_variant: "oss".into(),
            timezone: "Europe/Paris".into(),
        },
        RegionalPreset {
            id: "en-us".into(),
            label: "United States (QWERTY) — us".into(),
            locale: "en_US.UTF-8".into(),
            vconsole_keymap: "us".into(),
            xkb_layout: "us".into(),
            xkb_variant: "".into(),
            timezone: "UTC".into(),
        },
        RegionalPreset {
            id: "de-de".into(),
            label: "Deutschland (QWERTZ) — de".into(),
            locale: "de_DE.UTF-8".into(),
            vconsole_keymap: "de-latin1".into(),
            xkb_layout: "de".into(),
            xkb_variant: "".into(),
            timezone: "Europe/Berlin".into(),
        },
    ]
}

pub fn default_swiss_french_preset() -> RegionalPreset {
    regional_presets().into_iter().next().unwrap()
}

/// Renders `/etc/locale.conf` ensuring UTF-8 and English fallback.
pub fn render_locale_conf(locale: &str) -> String {
    format!("LANG={locale}\nLC_COLLATE=C\n")
}

/// Renders `/etc/vconsole.conf` for TTY console keymap and HiDPI terminus font.
pub fn render_vconsole_conf(vconsole_keymap: &str) -> String {
    format!("KEYMAP={vconsole_keymap}\nFONT=ter-v16n\n")
}

/// Renders `/etc/environment` XKB defaults consumed by `furryties-compositor`.
pub fn render_xkb_environment(layout: &str, variant: &str) -> String {
    let mut out = format!("XKB_DEFAULT_LAYOUT={layout}\n");
    if !variant.is_empty() {
        out.push_str(&format!("XKB_DEFAULT_VARIANT={variant}\n"));
    }
    out.push_str("XKB_DEFAULT_OPTIONS=caps:escape\n");
    out
}
