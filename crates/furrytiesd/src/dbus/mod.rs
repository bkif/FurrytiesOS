//! D-Bus system/session service caches and controllers:
//! NetworkManager, BlueZ, UPower, and MPRIS2 media players.

pub mod bluez;
pub mod mpris;
pub mod network_manager;
pub mod upower;

// Convenience re-exports preserving compatibility with earlier callers.
pub use bluez as bluetooth;
pub use network_manager as network;
