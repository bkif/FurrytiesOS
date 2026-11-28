//! Complete VT100/VT220/xterm ANSI emulation subsystem (`CSI`, `OSC`, `SGR`, DEC modes).

pub mod csi;
pub mod modes;
pub mod osc;
pub mod parser;
pub mod sgr;

pub use parser::AnsiProcessor;
