//! Topic-based event subscription filtering, bitset fast-path matching,
//! coalescing queues, and per-client backpressure tracking.

use crate::protocol::Event;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Granular event topics clients can subscribe to, avoiding unnecessary wakeups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventTopic {
    Metrics,
    Thermals,
    Disk,
    Battery,
    Theme,
    Glass,
    Keymap,
    Workspaces,
    Outputs,
    Notifications,
    Profile,
    Audio,
    Network,
    Bluetooth,
    Brightness,
    Wallpaper,
    Settings,
    Packages,
    AiStream,
    Code,
}

impl EventTopic {
    /// Classifies an [`Event`] into its [`EventTopic`].
    pub fn of(event: &Event) -> Self {
        match event {
            Event::MetricsTick(_) => Self::Metrics,
            Event::ThermalUpdated(_) => Self::Thermals,
            Event::DiskUpdated(_) => Self::Disk,
            Event::BatteryUpdated(_) => Self::Battery,
            Event::ThemeUpdated(_) => Self::Theme,
            Event::GlassParamsUpdated(_) => Self::Glass,
            Event::KeymapChanged(_) => Self::Keymap,
            Event::WorkspacesChanged(_) => Self::Workspaces,
            Event::OutputsChanged(_) => Self::Outputs,
            Event::NotificationAdded(_) | Event::NotificationDismissed(_) => Self::Notifications,
            Event::ProfileChanged(_) => Self::Profile,
            Event::AudioChanged(_) => Self::Audio,
            Event::NetworkChanged(_) => Self::Network,
            Event::BluetoothChanged(_) => Self::Bluetooth,
            Event::BrightnessChanged(_) => Self::Brightness,
            Event::WallpaperChanged(_) => Self::Wallpaper,
            Event::SettingsChanged(_) => Self::Settings,
            Event::PackagesChanged(_) => Self::Packages,
            Event::AiStreamChunk(_) => Self::AiStream,
            Event::CodeDiagnosticsUpdated(_) => Self::Code,
        }
    }

    /// Stable bit index in `0..20` for lock-free [`TopicBitset`] matching.
    pub const fn bit_index(self) -> u32 {
        match self {
            Self::Metrics => 0,
            Self::Thermals => 1,
            Self::Disk => 2,
            Self::Battery => 3,
            Self::Theme => 4,
            Self::Glass => 5,
            Self::Keymap => 6,
            Self::Workspaces => 7,
            Self::Outputs => 8,
            Self::Notifications => 9,
            Self::Profile => 10,
            Self::Audio => 11,
            Self::Network => 12,
            Self::Bluetooth => 13,
            Self::Brightness => 14,
            Self::Wallpaper => 15,
            Self::Settings => 16,
            Self::Packages => 17,
            Self::AiStream => 18,
            Self::Code => 19,
        }
    }

    /// Returns all available event topics.
    pub fn all() -> &'static [Self] {
        &[
            Self::Metrics,
            Self::Thermals,
            Self::Disk,
            Self::Battery,
            Self::Theme,
            Self::Glass,
            Self::Keymap,
            Self::Workspaces,
            Self::Outputs,
            Self::Notifications,
            Self::Profile,
            Self::Audio,
            Self::Network,
            Self::Bluetooth,
            Self::Brightness,
            Self::Wallpaper,
            Self::Settings,
            Self::Packages,
            Self::AiStream,
            Self::Code,
        ]
    }
}

/// Compact `u64` bitmask representation of subscribed [`EventTopic`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TopicBitset(u64);

impl TopicBitset {
    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn all() -> Self {
        Self((1u64 << 20) - 1)
    }

    pub const fn mask(topic: EventTopic) -> u64 {
        1u64 << topic.bit_index()
    }

    pub fn insert(&mut self, topic: EventTopic) {
        self.0 |= Self::mask(topic);
    }

    pub fn remove(&mut self, topic: EventTopic) {
        self.0 &= !Self::mask(topic);
    }

    pub const fn contains(self, topic: EventTopic) -> bool {
        (self.0 & Self::mask(topic)) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn len(self) -> u32 {
        self.0.count_ones()
    }

    pub fn to_vec(self) -> Vec<EventTopic> {
        EventTopic::all()
            .iter()
            .copied()
            .filter(|t| self.contains(*t))
            .collect()
    }

    pub fn from_topics(topics: impl IntoIterator<Item = EventTopic>) -> Self {
        let mut set = Self::empty();
        for t in topics {
            set.insert(t);
        }
        set
    }
}

/// Per-client subscription filter and lag/backpressure statistics.
#[derive(Debug, Clone)]
pub struct SubscriptionFilter {
    topics: HashSet<EventTopic>,
    bitset: TopicBitset,
    allow_all: bool,
    dropped_events: u64,
    delivered_events: u64,
    coalesced_events: u64,
}

impl SubscriptionFilter {
    /// Creates a filter that accepts all event topics.
    pub fn all() -> Self {
        Self {
            topics: HashSet::new(),
            bitset: TopicBitset::all(),
            allow_all: true,
            dropped_events: 0,
            delivered_events: 0,
            coalesced_events: 0,
        }
    }

    /// Creates an empty filter that blocks all events until subscribed.
    pub fn none() -> Self {
        Self {
            topics: HashSet::new(),
            bitset: TopicBitset::empty(),
            allow_all: false,
            dropped_events: 0,
            delivered_events: 0,
            coalesced_events: 0,
        }
    }

    /// Creates a filter that only accepts the specified `topics`.
    pub fn only(topics: impl IntoIterator<Item = EventTopic>) -> Self {
        let mut set = HashSet::new();
        let mut bitset = TopicBitset::empty();
        for t in topics {
            set.insert(t);
            bitset.insert(t);
        }
        Self {
            topics: set,
            bitset,
            allow_all: false,
            dropped_events: 0,
            delivered_events: 0,
            coalesced_events: 0,
        }
    }

    pub fn add_topic(&mut self, topic: EventTopic) {
        if self.allow_all {
            self.allow_all = false;
            self.topics.clear();
            self.bitset = TopicBitset::empty();
        }
        self.topics.insert(topic);
        self.bitset.insert(topic);
    }

    pub fn add_topics(&mut self, topics: impl IntoIterator<Item = EventTopic>) {
        if self.allow_all {
            self.allow_all = false;
            self.topics.clear();
            self.bitset = TopicBitset::empty();
        }
        for t in topics {
            self.topics.insert(t);
            self.bitset.insert(t);
        }
    }

    pub fn remove_topic(&mut self, topic: EventTopic) {
        if self.allow_all {
            self.topics = EventTopic::all().iter().copied().collect();
            self.bitset = TopicBitset::all();
            self.allow_all = false;
        }
        self.topics.remove(&topic);
        self.bitset.remove(topic);
    }

    pub fn remove_topics(&mut self, topics: impl IntoIterator<Item = EventTopic>) {
        for t in topics {
            self.remove_topic(t);
        }
    }

    pub fn set_allow_all(&mut self) {
        self.allow_all = true;
        self.bitset = TopicBitset::all();
        self.topics.clear();
    }

    pub fn active_topics(&self) -> Vec<EventTopic> {
        if self.allow_all {
            EventTopic::all().to_vec()
        } else {
            self.bitset.to_vec()
        }
    }

    pub fn is_subscribed(&self) -> bool {
        self.allow_all || !self.bitset.is_empty()
    }

    pub fn matches(&self, event: &Event) -> bool {
        self.allow_all || self.bitset.contains(EventTopic::of(event))
    }

    pub fn matches_topic(&self, topic: EventTopic) -> bool {
        self.allow_all || self.bitset.contains(topic)
    }

    pub fn record_delivered(&mut self) {
        self.delivered_events += 1;
    }

    pub fn record_dropped(&mut self, count: u64) {
        self.dropped_events += count;
    }

    pub fn record_coalesced(&mut self) {
        self.coalesced_events += 1;
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.delivered_events, self.dropped_events)
    }

    pub fn coalesced_count(&self) -> u64 {
        self.coalesced_events
    }
}

impl Default for SubscriptionFilter {
    fn default() -> Self {
        Self::all()
    }
}

/// Bounded per-client outbound event queue with coalescing for high-frequency
/// telemetry ticks so slow UI clients never starve critical state transitions.
#[derive(Debug)]
pub struct CoalescingEventQueue {
    capacity: usize,
    queue: VecDeque<Event>,
    dropped: u64,
    coalesced: u64,
}

impl CoalescingEventQueue {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(4);
        Self {
            capacity: cap,
            queue: VecDeque::with_capacity(cap),
            dropped: 0,
            coalesced: 0,
        }
    }

    /// Enqueues an event. If the event is coalescable and an older event of the
    /// same [`EventTopic`] is already queued, replaces it in place.
    pub fn push(&mut self, event: Event) {
        if event.is_coalescable() {
            let topic = event.topic();
            if let Some(existing) = self.queue.iter_mut().find(|e| e.topic() == topic) {
                *existing = event;
                self.coalesced += 1;
                return;
            }
        }

        if self.queue.len() >= self.capacity {
            // Prefer evicting the oldest coalescable event before dropping non-coalescable state.
            if let Some(idx) = self.queue.iter().position(|e| e.is_coalescable()) {
                self.queue.remove(idx);
            } else {
                self.queue.pop_front();
            }
            self.dropped += 1;
        }
        self.queue.push_back(event);
    }

    pub fn pop(&mut self) -> Option<Event> {
        self.queue.pop_front()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn coalesced(&self) -> u64 {
        self.coalesced
    }
}

/// Server-wide registry tracking per-client topic subscriptions for observability.
#[derive(Debug, Default)]
pub struct SubscriptionRegistry {
    clients: HashMap<u64, TopicBitset>,
}

impl SubscriptionRegistry {
    pub fn register(&mut self, client_id: u64, bitset: TopicBitset) {
        self.clients.insert(client_id, bitset);
    }

    pub fn unregister(&mut self, client_id: u64) {
        self.clients.remove(&client_id);
    }

    pub fn subscriber_count_for(&self, topic: EventTopic) -> usize {
        self.clients.values().filter(|b| b.contains(topic)).count()
    }

    pub fn total_subscribers(&self) -> usize {
        self.clients.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{HardwareMetrics, PerformanceProfile};

    #[test]
    fn bitset_covers_all_topics() {
        let all = TopicBitset::all();
        assert_eq!(all.len() as usize, EventTopic::all().len());
        for topic in EventTopic::all() {
            assert!(all.contains(*topic));
        }
    }

    #[test]
    fn coalescing_queue_deduplicates_metrics_and_preserves_profile_events() {
        let mut q = CoalescingEventQueue::new(4);
        q.push(Event::ProfileChanged(PerformanceProfile::Gaming));
        q.push(Event::MetricsTick(HardwareMetrics {
            uptime_secs: 1,
            ..HardwareMetrics::default()
        }));
        q.push(Event::MetricsTick(HardwareMetrics {
            uptime_secs: 2,
            ..HardwareMetrics::default()
        }));
        assert_eq!(q.len(), 2);
        assert_eq!(q.coalesced(), 1);
        assert!(matches!(
            q.pop(),
            Some(Event::ProfileChanged(PerformanceProfile::Gaming))
        ));
        match q.pop() {
            Some(Event::MetricsTick(m)) => assert_eq!(m.uptime_secs, 2),
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
