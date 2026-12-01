//! Input subsystems: Linux `/dev/input/event*` evdev polling, keybindings,
//! Swiss-French `ch(fr)` XKB translation, multi-touch touchpad gestures,
//! and Wayland pointer constraints.

pub mod evdev;
pub mod gestures;
pub mod keybinds;
pub mod pointer_constraints;
pub mod xkb_ch_fr;
