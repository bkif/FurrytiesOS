//! Per-application PipeWire mixer state, dB <-> linear cubic volume curves,
//! and stream-to-sink routing table.

use crate::audio::pipewire::PipeWireTopology;
use std::collections::BTreeMap;

/// Kind of PipeWire hardware audio endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioNodeKind {
    Sink,
    Source,
}

/// Hardware or virtual PipeWire audio sink/source node.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioNode {
    pub id: u32,
    pub name: String,
    pub kind: AudioNodeKind,
    pub volume: f32,
    pub muted: bool,
    pub is_default: bool,
}

/// Per-application PipeWire playback stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioStream {
    pub id: u32,
    pub app_name: String,
    pub volume: f32,
    pub muted: bool,
    pub target_sink_id: Option<u32>,
}

/// Stateful per-application audio mixer cache synchronized with PipeWire.
#[derive(Debug, Default)]
pub struct AudioMixer {
    sinks: BTreeMap<u32, AudioNode>,
    sources: BTreeMap<u32, AudioNode>,
    streams: BTreeMap<u32, AudioStream>,
}

impl AudioMixer {
    pub fn apply_topology(&mut self, topo: PipeWireTopology) {
        self.sinks.clear();
        for s in topo.sinks {
            self.sinks.insert(s.id, s);
        }
        self.sources.clear();
        for s in topo.sources {
            self.sources.insert(s.id, s);
        }
        // Preserve per-stream custom volumes when streams stay alive across polls.
        let mut next_streams = BTreeMap::new();
        for mut st in topo.streams {
            if let Some(prev) = self.streams.get(&st.id) {
                st.volume = prev.volume;
                st.muted = prev.muted;
                st.target_sink_id = prev.target_sink_id;
            }
            next_streams.insert(st.id, st);
        }
        self.streams = next_streams;
    }

    pub fn set_stream_volume(&mut self, stream_id: u32, volume: f32, muted: bool) -> bool {
        if let Some(st) = self.streams.get_mut(&stream_id) {
            st.volume = volume.clamp(0.0, 1.5);
            st.muted = muted;
            true
        } else {
            false
        }
    }

    pub fn route_stream_to_sink(&mut self, stream_id: u32, sink_id: u32) -> bool {
        if !self.sinks.contains_key(&sink_id) {
            return false;
        }
        if let Some(st) = self.streams.get_mut(&stream_id) {
            st.target_sink_id = Some(sink_id);
            true
        } else {
            false
        }
    }

    pub fn set_default_sink(&mut self, sink_id: u32) -> bool {
        if !self.sinks.contains_key(&sink_id) {
            return false;
        }
        for node in self.sinks.values_mut() {
            node.is_default = node.id == sink_id;
        }
        true
    }

    pub fn sinks(&self) -> Vec<&AudioNode> {
        self.sinks.values().collect()
    }

    pub fn sources(&self) -> Vec<&AudioNode> {
        self.sources.values().collect()
    }

    pub fn streams(&self) -> Vec<&AudioStream> {
        self.streams.values().collect()
    }
}

/// Converts a linear PipeWire volume (`0.0..=1.5`) into perceptual decibels (dB).
pub fn linear_to_db(linear: f32) -> f32 {
    if linear <= 0.0001 {
        -80.0
    } else {
        20.0 * linear.log10()
    }
}

/// Converts decibels (`-80.0..=+6.0 dB`) back into a linear PipeWire multiplier.
pub fn db_to_linear(db: f32) -> f32 {
    if db <= -80.0 {
        0.0
    } else {
        10.0f32.powf(db / 20.0).clamp(0.0, 1.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_linear_conversion_roundtrips() {
        for lin in [0.1f32, 0.5, 1.0, 1.25] {
            let db = linear_to_db(lin);
            let back = db_to_linear(db);
            assert!((lin - back).abs() < 0.001);
        }
    }
}
