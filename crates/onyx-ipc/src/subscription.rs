//! Topic-based event subscription filtering and per-client backpressure tracking.

use crate::protocol::Event;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Granular event topics clients can subscribe to, avoiding unnecessary wakeups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventTopic {
    Metrics,
    Theme,
    Workspaces,
    Notifications,
    Profile,
    Audio,
    Network,
    Bluetooth,
    Brightness,
    Wallpaper,
}

impl EventTopic {
    /// Classifies an [`Event`] into its [`EventTopic`].
    pub fn of(event: &Event) -> Self {
        match event {
            Event::MetricsTick(_) => Self::Metrics,
            Event::ThemeUpdated(_) => Self::Theme,
            Event::WorkspacesChanged(_) => Self::Workspaces,
            Event::NotificationAdded(_) => Self::Notifications,
            Event::ProfileChanged(_) => Self::Profile,
            Event::AudioChanged(_) => Self::Audio,
            Event::NetworkChanged(_) => Self::Network,
            Event::BluetoothChanged(_) => Self::Bluetooth,
            Event::BrightnessChanged(_) => Self::Brightness,
            Event::WallpaperChanged(_) => Self::Wallpaper,
        }
    }

    /// Returns all available event topics.
    pub fn all() -> &'static [Self] {
        &[
            Self::Metrics,
            Self::Theme,
            Self::Workspaces,
            Self::Notifications,
            Self::Profile,
            Self::Audio,
            Self::Network,
            Self::Bluetooth,
            Self::Brightness,
            Self::Wallpaper,
        ]
    }
}

/// Per-client subscription filter and lag/backpressure statistics.
#[derive(Debug, Clone)]
pub struct SubscriptionFilter {
    topics: HashSet<EventTopic>,
    allow_all: bool,
    dropped_events: u64,
    delivered_events: u64,
}

impl SubscriptionFilter {
    /// Creates a filter that accepts all event topics.
    pub fn all() -> Self {
        Self {
            topics: HashSet::new(),
            allow_all: true,
            dropped_events: 0,
            delivered_events: 0,
        }
    }

    /// Creates a filter that only accepts the specified `topics`.
    pub fn only(topics: impl IntoIterator<Item = EventTopic>) -> Self {
        Self {
            topics: topics.into_iter().collect(),
            allow_all: false,
            dropped_events: 0,
            delivered_events: 0,
        }
    }

    pub fn add_topic(&mut self, topic: EventTopic) {
        self.allow_all = false;
        self.topics.insert(topic);
    }

    pub fn remove_topic(&mut self, topic: EventTopic) {
        if self.allow_all {
            self.topics = EventTopic::all().iter().copied().collect();
            self.allow_all = false;
        }
        self.topics.remove(&topic);
    }

    pub fn matches(&self, event: &Event) -> bool {
        self.allow_all || self.topics.contains(&EventTopic::of(event))
    }

    pub fn record_delivered(&mut self) {
        self.delivered_events += 1;
    }

    pub fn record_dropped(&mut self, count: u64) {
        self.dropped_events += count;
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.delivered_events, self.dropped_events)
    }
}

impl Default for SubscriptionFilter {
    fn default() -> Self {
        Self::all()
    }
}
