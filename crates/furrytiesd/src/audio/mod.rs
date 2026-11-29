//! PipeWire audio control and per-application mixer routing via `wpctl`.

pub mod mixer;
pub mod pipewire;

pub use mixer::{AudioMixer, AudioNode, AudioNodeKind, AudioStream};
pub use pipewire::{
    parse_wpctl_status, parse_wpctl_volume, query_audio_state, set_audio, set_default_node,
    set_node_volume,
};
