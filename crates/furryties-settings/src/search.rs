//! Instant fuzzy catalog search across all FurrytiesOS settings pages, keys, and synonyms.

use serde::{Deserialize, Serialize};

/// Navigation page identifier inside `furryties-settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsPage {
    #[default]
    Appearance,
    Displays,
    Keyboard,
    Network,
    Bluetooth,
    Sound,
    Profiles,
    About,
}

impl SettingsPage {
    pub fn all() -> &'static [Self] {
        &[
            Self::Appearance,
            Self::Displays,
            Self::Keyboard,
            Self::Network,
            Self::Bluetooth,
            Self::Sound,
            Self::Profiles,
            Self::About,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance & Glass",
            Self::Displays => "Displays & HDR",
            Self::Keyboard => "Keyboard & Input",
            Self::Network => "Network & Firewall",
            Self::Bluetooth => "Bluetooth",
            Self::Sound => "Sound & PipeWire",
            Self::Profiles => "Profiles, Gaming & AI",
            Self::About => "About FurrytiesOS",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Displays => "displays",
            Self::Keyboard => "keyboard",
            Self::Network => "network",
            Self::Bluetooth => "bluetooth",
            Self::Sound => "sound",
            Self::Profiles => "profiles",
            Self::About => "about",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "appearance" | "theme" | "glass" => Some(Self::Appearance),
            "display" | "displays" | "monitor" | "hdr" => Some(Self::Displays),
            "keyboard" | "input" | "keymap" | "mouse" => Some(Self::Keyboard),
            "network" | "wifi" | "dns" | "firewall" => Some(Self::Network),
            "bluetooth" | "bt" => Some(Self::Bluetooth),
            "sound" | "audio" | "pipewire" => Some(Self::Sound),
            "profiles" | "power" | "gaming" | "ai" | "dev-ai" => Some(Self::Profiles),
            "about" | "system" | "hardware" => Some(Self::About),
            _ => None,
        }
    }
}

/// Indexed setting entry searchable from the `furryties-settings` top search bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogEntry {
    pub page: SettingsPage,
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
}

/// Ranked search hit returned by [`search_settings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub entry: CatalogEntry,
    pub score: i32,
}

/// Complete static catalog of FurrytiesOS settings entries.
pub fn settings_catalog() -> Vec<CatalogEntry> {
    vec![
        CatalogEntry {
            page: SettingsPage::Appearance,
            key: "appearance.dark_mode",
            title: "Dark / Light Mode",
            description: "Toggle obsidian dark surfaces vs daylight crystal surfaces.",
            keywords: &["dark", "light", "theme", "night", "color"],
        },
        CatalogEntry {
            page: SettingsPage::Appearance,
            key: "appearance.seed_hex",
            title: "Matugen HCT Accent Seed",
            description: "Dynamic Material You seed color extracted from wallpaper or custom hex.",
            keywords: &["matugen", "hct", "accent", "color", "seed", "wallpaper", "hex"],
        },
        CatalogEntry {
            page: SettingsPage::Appearance,
            key: "appearance.glass_blur_radius",
            title: "Liquid Glass Blur Radius",
            description: "Dual-pass Kawase backdrop blur radius (0–64 px).",
            keywords: &["blur", "glass", "kawase", "frosted", "shader", "opacity", "refraction", "ior"],
        },
        CatalogEntry {
            page: SettingsPage::Appearance,
            key: "appearance.glass_refraction_ior",
            title: "Optical Refraction & Chromatic Dispersion",
            description: "Snell's Law index of refraction (1.0–2.2) and RGB chromatic edge offset.",
            keywords: &["ior", "refraction", "chromatic", "prism", "glass", "specular", "rim"],
        },
        CatalogEntry {
            page: SettingsPage::Appearance,
            key: "appearance.fonts",
            title: "Typography & Monospace Font",
            description: "Configure UI font (Inter) and monospace terminal/IDE font (JetBrains Mono).",
            keywords: &["font", "typography", "inter", "jetbrains", "size", "cursor"],
        },
        CatalogEntry {
            page: SettingsPage::Displays,
            key: "display.outputs",
            title: "Monitor Resolution, Refresh Rate & Scale",
            description: "Configure multi-monitor geometry, fractional scaling, and rotation.",
            keywords: &["monitor", "screen", "resolution", "hz", "refresh", "scale", "fractional", "dp"],
        },
        CatalogEntry {
            page: SettingsPage::Displays,
            key: "display.vrr_hdr",
            title: "Adaptive Sync (VRR) & HDR",
            description: "Enable FreeSync/G-SYNC variable refresh rate and HDR10 tone mapping.",
            keywords: &["vrr", "freesync", "gsync", "hdr", "adaptive", "scanout", "tearing"],
        },
        CatalogEntry {
            page: SettingsPage::Displays,
            key: "display.night_light",
            title: "Night Light Color Temperature",
            description: "Warm evening display spectrum schedule (2000K–6500K).",
            keywords: &["night", "blue", "light", "warm", "kelvin", "redshift"],
        },
        CatalogEntry {
            page: SettingsPage::Keyboard,
            key: "input.keymap",
            title: "XKB Keyboard Layout (Swiss-French ch(fr))",
            description: "Switch Wayland XKB layout, variant, CapsLock->Escape, and repeat rate.",
            keywords: &["keymap", "keyboard", "xkb", "swiss", "french", "ch", "fr", "us", "caps", "repeat"],
        },
        CatalogEntry {
            page: SettingsPage::Keyboard,
            key: "input.pointer",
            title: "Mouse Sensitivity & Flat Acceleration",
            description: "Configure libinput flat vs adaptive acceleration and touchpad gestures.",
            keywords: &["mouse", "touchpad", "scroll", "tap", "sensitivity", "accel", "libinput"],
        },
        CatalogEntry {
            page: SettingsPage::Keyboard,
            key: "input.keybinds",
            title: "Compositor Keybindings",
            description: "Customize Super+Space launcher, Super+A AI assistant, and window management keys.",
            keywords: &["shortcut", "hotkey", "keybind", "super", "compositor"],
        },
        CatalogEntry {
            page: SettingsPage::Network,
            key: "network.dns",
            title: "DNS-over-TLS Privacy Resolver",
            description: "Configure Quad9, Cloudflare, Mullvad DoT or custom encrypted DNS servers.",
            keywords: &["dns", "dot", "quad9", "cloudflare", "privacy", "wifi", "mac", "vpn", "wireguard"],
        },
        CatalogEntry {
            page: SettingsPage::Network,
            key: "network.firewall",
            title: "nftables System Firewall",
            description: "Default-deny inbound packet filter with optional LAN mDNS discovery.",
            keywords: &["firewall", "nftables", "security", "ports", "mdns", "network"],
        },
        CatalogEntry {
            page: SettingsPage::Bluetooth,
            key: "bluetooth.audio",
            title: "Bluetooth Controller & Audio Codecs",
            description: "Manage discoverability, auto-reconnect, and LDAC / aptX-HD / AAC preference.",
            keywords: &["bluetooth", "bt", "ldac", "aptx", "aac", "headphones", "pair"],
        },
        CatalogEntry {
            page: SettingsPage::Sound,
            key: "audio.volume",
            title: "PipeWire Output Volume & Microphone Gain",
            description: "Adjust master sink volume, over-amplification, and RNNoise mic suppression.",
            keywords: &["audio", "sound", "volume", "mute", "microphone", "rnnoise", "sink"],
        },
        CatalogEntry {
            page: SettingsPage::Sound,
            key: "audio.latency",
            title: "PipeWire Quantum & Low-Latency Studio Mode",
            description: "Switch between 64-sample Studio (~1.3ms), Balanced (256), and Power Saving (1024).",
            keywords: &["pipewire", "quantum", "latency", "jack", "studio", "48khz", "sample"],
        },
        CatalogEntry {
            page: SettingsPage::Profiles,
            key: "power.profile",
            title: "Performance Profile (Gaming / Dev-AI / Silent)",
            description: "Switch CPU governor, GPU power limit, ZRAM zstd ratio, and battery cap.",
            keywords: &["profile", "gaming", "dev-ai", "silent", "governor", "zram", "battery", "power"],
        },
        CatalogEntry {
            page: SettingsPage::Profiles,
            key: "gaming.stack",
            title: "GameMode, MangoHud & Gamescope",
            description: "Configure Steam launch options, FSR upscaling, and default GE-Proton version.",
            keywords: &["gamemode", "mangohud", "gamescope", "proton", "steam", "fsr", "fps"],
        },
        CatalogEntry {
            page: SettingsPage::Profiles,
            key: "dev_ai.ollama",
            title: "Local Ollama AI Runtime & Developer Toolchain",
            description: "Configure Ollama host/model, GPU layer offload, tool confirmation, mold & sccache.",
            keywords: &["ollama", "ai", "llm", "cuda", "gpu", "model", "podman", "docker", "mold", "sccache"],
        },
        CatalogEntry {
            page: SettingsPage::About,
            key: "about.system",
            title: "FurrytiesOS Version, Kernel & Hardware Info",
            description: "Inspect FurrytiesOS build, Linux-Zen kernel, Wayland compositor, and license.",
            keywords: &["about", "version", "kernel", "hardware", "license", "furryties", "arch"],
        },
    ]
}

/// Performs ranked fuzzy/substring search across the settings catalog.
pub fn search_settings(query: &str) -> Vec<SearchHit> {
    let q = query.trim().to_ascii_lowercase();
    let catalog = settings_catalog();
    if q.is_empty() {
        return catalog
            .into_iter()
            .map(|entry| SearchHit { entry, score: 0 })
            .collect();
    }

    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut hits = Vec::new();

    for entry in catalog {
        let title_l = entry.title.to_ascii_lowercase();
        let desc_l = entry.description.to_ascii_lowercase();
        let key_l = entry.key.to_ascii_lowercase();
        let page_l = entry.page.label().to_ascii_lowercase();

        let mut total_score = 0i32;
        let mut all_matched = true;

        for tok in &tokens {
            let mut tok_score = 0i32;
            if entry.keywords.iter().any(|kw| *kw == *tok) {
                tok_score += 120;
            } else if entry.keywords.iter().any(|kw| kw.contains(tok)) {
                tok_score += 80;
            }
            if title_l.contains(tok) {
                tok_score += 90;
                if title_l.starts_with(tok) {
                    tok_score += 20;
                }
            }
            if key_l.contains(tok) {
                tok_score += 65;
            }
            if desc_l.contains(tok) {
                tok_score += 40;
            }
            if page_l.contains(tok) {
                tok_score += 30;
            }
            if tok_score == 0 {
                // Fallback subsequence fuzzy match against title
                if let Some(fscore) = fuzzy_subsequence(&title_l, tok) {
                    tok_score += fscore;
                } else {
                    all_matched = false;
                    break;
                }
            }
            total_score += tok_score;
        }

        if all_matched && total_score > 0 {
            hits.push(SearchHit {
                entry,
                score: total_score,
            });
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.entry.title.cmp(b.entry.title))
    });
    hits
}

fn fuzzy_subsequence(haystack: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut n_chars = needle.chars().peekable();
    let mut consecutive = 0i32;
    let mut score = 0i32;
    for ch in haystack.chars() {
        if n_chars.peek() == Some(&ch) {
            n_chars.next();
            consecutive += 1;
            score += 6 + consecutive * 2;
        } else {
            consecutive = 0;
        }
    }
    if n_chars.peek().is_none() {
        Some(score)
    } else {
        None
    }
}
