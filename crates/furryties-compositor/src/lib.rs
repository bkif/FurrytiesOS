//! `furryties-compositor` library crate exposing Wayland protocols, multi-monitor
//! output management, BSP/Master-Stack/Monocle/Floating layouts, Swiss-French
//! `ch(fr)` XKB translation, gestures, pointer constraints, damage tracking,
//! Liquid Glass scene graph compilation, and compositor state orchestration.

pub mod apps;
pub mod backend;
pub mod drm_blitter;
pub mod gestures;
pub mod input;
pub mod ipc_bridge;
pub mod layout;
pub mod output_hotplug;
pub mod overview;
pub mod render;
pub mod screenshot;
pub mod state;
pub mod video_wallpaper;
pub mod wayland;
pub mod window_rules;
