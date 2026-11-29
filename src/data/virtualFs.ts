import type { VirtualFileNode } from '../types/onyx';

export const INITIAL_VIRTUAL_FS: VirtualFileNode[] = [
  {
    path: '/home/onyx',
    name: 'onyx',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-29 05:14',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/Projects',
    name: 'Projects',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-29 05:10',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/Projects/onyx-os',
    name: 'onyx-os',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-29 05:10',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/Projects/onyx-os/Cargo.toml',
    name: 'Cargo.toml',
    kind: 'file',
    sizeBytes: 1404,
    modified: '2026-11-29 04:58',
    permissions: '-rw-r--r--',
    gitStatus: 'clean',
    language: 'toml',
    content: `[workspace]
resolver = "2"
members = [
    "crates/onyx-ipc",
    "crates/onyxd",
    "crates/onyx-ctl",
    "crates/onyx-theme",
    "crates/onyx-ui",
    "crates/onyx-compositor",
    "crates/onyx-shell",
    "crates/onyx-term",
    "crates/onyx-files",
    "crates/onyx-monitor",
    "crates/onyx-code",
    "crates/onyx-pkg",
    "crates/onyx-settings",
    "crates/onyx-ai",
]

[workspace.package]
version = "0.1.0"
edition = "2021"`,
  },
  {
    path: '/home/onyx/Projects/onyx-os/shell_state.rs',
    name: 'shell_state.rs',
    kind: 'file',
    sizeBytes: 2180,
    modified: '2026-11-29 05:05',
    permissions: '-rw-r--r--',
    gitStatus: 'M',
    language: 'rust',
    content: `//! Central ShellState state machine coordinating onyx-shell surfaces.

use onyx_ipc::protocol::{CompositorAction, Event, Request};
use onyx_ipc::types::SystemStatus;

pub struct ShellState {
    pub status: SystemStatus,
    pub frame_count: u64,
}

impl ShellState {
    pub fn handle_ipc_event(&mut self, ev: Event) {
        match ev {
            Event::MetricsTick(m) => {
                self.status.metrics = m;
            }
            Event::ThemeUpdated(t) => {
                self.status.theme = *t;
            }
            Event::ProfileChanged(p) => {
                self.status.profile = p;
            }
            _ => {}
        }
    }
}`,
  },
  {
    path: '/home/onyx/Projects/onyx-os/glass_presets.rs',
    name: 'glass_presets.rs',
    kind: 'file',
    sizeBytes: 1640,
    modified: '2026-11-29 04:40',
    permissions: '-rw-r--r--',
    gitStatus: 'A',
    language: 'rust',
    content: `//! Curated optical material presets for Onyx OS Liquid Glass surfaces.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassPreset {
    FrostedObsidian,
    CrystalDaylight,
    UltraClear,
    HighContrast,
    GamingHud,
    DeepFocus,
}

pub struct GlassMaterialProfile {
    pub tint_alpha: f32,
    pub blur_radius: f32,
    pub refraction_ior: f32,
    pub corner_radius: f32,
    pub kawase_passes: u32,
}`,
  },
  {
    path: '/home/onyx/Projects/onyx-os/keybinds.rs',
    name: 'keybinds.rs',
    kind: 'file',
    sizeBytes: 1120,
    modified: '2026-11-28 22:19',
    permissions: '-rw-r--r--',
    gitStatus: 'clean',
    language: 'rust',
    content: `//! Default Swiss French (ch-fr) Wayland compositor keybindings.

pub const DEFAULT_KEYBINDS: &[(&str, &str)] = &[
    ("Super + Return", "Launch onyx-term"),
    ("Super + Space",  "Toggle application launcher"),
    ("Super + E",      "Launch onyx-files"),
    ("Super + M",      "Launch onyx-monitor"),
    ("Super + Q",      "Close focused window"),
    ("Super + F",      "Toggle fullscreen"),
    ("Super + 1..9",   "Switch workspace"),
    ("Super + L",      "Lock session (ext-session-lock-v1)"),
];`,
  },
  {
    path: '/home/onyx/Documents',
    name: 'Documents',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-28 19:30',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/Documents/architecture.md',
    name: 'architecture.md',
    kind: 'file',
    sizeBytes: 1290,
    modified: '2026-11-28 19:30',
    permissions: '-rw-r--r--',
    gitStatus: 'clean',
    language: 'markdown',
    content: `# Onyx OS Architecture Notes

Onyx OS pairs a minimal Arch Linux base with a Rust-native Wayland desktop stack:

1. **onyxd** — System telemetry, PipeWire mixer, NetworkManager & BlueZ D-Bus bridge.
2. **onyx-ipc** — Length-prefixed Unix Domain Socket bus connecting all desktop services.
3. **onyx-compositor** — DRM/KMS Wayland compositor with BSP, Master-Stack, and Floating layouts.
4. **onyx-theme** — CIE/CAM16/HCT color space with Wu wallpaper quantization and Liquid Glass uniforms.
5. **onyx-shell** — Layer-shell top bar, magnifying dock, launcher, control center, OSD, and lockscreen.`,
  },
  {
    path: '/home/onyx/.config',
    name: '.config',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-29 05:12',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/.config/onyx',
    name: 'onyx',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-29 05:12',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/home/onyx/.config/onyx/settings.json',
    name: 'settings.json',
    kind: 'file',
    sizeBytes: 512,
    modified: '2026-11-29 05:12',
    permissions: '-rw-r--r--',
    gitStatus: 'M',
    language: 'json',
    content: `{
  "schema_version": 1,
  "profile": "dev-ai",
  "keymap": {
    "layout": "ch",
    "variant": "fr"
  },
  "appearance": {
    "dark_mode": true,
    "preset": "frosted-obsidian",
    "variant": "tonal-spot",
    "seed_hex": "#7A67D6"
  }
}`,
  },
  {
    path: '/etc',
    name: 'etc',
    kind: 'dir',
    sizeBytes: 4096,
    modified: '2026-11-28 08:00',
    permissions: 'drwxr-xr-x',
  },
  {
    path: '/etc/os-release',
    name: 'os-release',
    kind: 'file',
    sizeBytes: 144,
    modified: '2026-11-28 08:00',
    permissions: '-rw-r--r--',
    gitStatus: 'clean',
    language: 'shell',
    content: `NAME="Onyx OS"
PRETTY_NAME="Onyx OS"
ID=onyx
ID_LIKE=arch
BUILD_ID=rolling
ANSI_COLOR="38;2;103;80;164"
HOME_URL="https://github.com/bkif/myos"`,
  },
];
