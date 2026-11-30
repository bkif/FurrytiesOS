//! `furrytiesd` library target exposing hardware telemetry, atomic performance
//! profiles, PipeWire audio mixer, D-Bus caches, config hot-reload, and daemon runner.

pub mod audio;
pub mod battery_care;
pub mod config;
pub mod daemon;
pub mod dbus;
pub mod profiles;
pub mod state;
pub mod supervisor;
pub mod telemetry;
