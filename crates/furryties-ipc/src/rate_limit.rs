//! Per-client token-bucket rate limiter with priority bypass and idle bucket eviction.

use crate::protocol::{Request, RequestPriority};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Configuration parameters for per-peer token-bucket rate limiting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateLimitConfig {
    /// Maximum token burst capacity per client.
    pub burst_capacity: f64,
    /// Sustained tokens replenished per second per client.
    pub refill_per_sec: f64,
    /// Whether `RequestPriority::Control` frames (`Ping`, `Heartbeat`, `Subscribe`) bypass limits.
    pub bypass_control_frames: bool,
    /// Idle duration after which inactive client buckets are evicted.
    pub idle_eviction_ttl: Duration,
    /// Maximum tracked clients before forced LRU eviction.
    pub max_tracked_clients: usize,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            burst_capacity: 120.0,
            refill_per_sec: 60.0,
            bypass_control_frames: true,
            idle_eviction_ttl: Duration::from_secs(300),
            max_tracked_clients: 1024,
        }
    }
}

/// Outcome of a rate-limit evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateLimitDecision {
    Allowed {
        remaining_tokens: f64,
    },
    Bypassed,
    Throttled {
        retry_after_ms: u64,
    },
}

impl RateLimitDecision {
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed { .. } | Self::Bypassed)
    }
}

/// Token bucket for a single connected peer.
#[derive(Debug, Clone)]
pub struct TokenBucket {
    tokens: f64,
    capacity: f64,
    refill_per_sec: f64,
    last_refill: Instant,
    last_seen: Instant,
    allowed_count: u64,
    throttled_count: u64,
}

impl TokenBucket {
    pub fn new(capacity: f64, refill_per_sec: f64, now: Instant) -> Self {
        Self {
            tokens: capacity,
            capacity: capacity.max(1.0),
            refill_per_sec: refill_per_sec.max(0.1),
            last_refill: now,
            last_seen: now,
            allowed_count: 0,
            throttled_count: 0,
        }
    }

    /// Replenishes tokens based on elapsed time and attempts to consume `cost` tokens.
    pub fn try_consume(&mut self, cost: f64, now: Instant) -> RateLimitDecision {
        self.refill(now);
        self.last_seen = now;
        let cost = cost.max(0.0);

        if self.tokens >= cost {
            self.tokens -= cost;
            self.allowed_count += 1;
            RateLimitDecision::Allowed {
                remaining_tokens: self.tokens,
            }
        } else {
            self.throttled_count += 1;
            let deficit = cost - self.tokens;
            let wait_secs = deficit / self.refill_per_sec;
            let retry_after_ms = (wait_secs * 1000.0).ceil().max(1.0) as u64;
            RateLimitDecision::Throttled { retry_after_ms }
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last_refill).as_secs_f64();
        if elapsed > 0.0 {
            self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
            self.last_refill = now;
        }
    }

    pub fn tokens(&self) -> f64 {
        self.tokens
    }

    pub fn counts(&self) -> (u64, u64) {
        (self.allowed_count, self.throttled_count)
    }
}

/// Computes the weighted token cost of a [`Request`] (heavy scans/AI prompts cost more).
pub fn request_token_cost(req: &Request) -> f64 {
    match req {
        Request::Ping
        | Request::Heartbeat { .. }
        | Request::Subscribe
        | Request::SubscribeTopics(_)
        | Request::UnsubscribeTopics(_) => 0.25,
        Request::ScanWifi
        | Request::PlanPackageTransaction { .. }
        | Request::AiPrompt(_) => 4.0,
        Request::ApplyTheme { .. } | Request::QueryPackages(_) => 2.0,
        _ => 1.0,
    }
}

/// Multi-client quota table enforcing per-client token-bucket limits.
#[derive(Debug)]
pub struct ClientQuotaTable {
    config: RateLimitConfig,
    buckets: HashMap<u64, TokenBucket>,
    total_throttled: u64,
}

impl ClientQuotaTable {
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            config,
            buckets: HashMap::new(),
            total_throttled: 0,
        }
    }

    /// Evaluates whether `client_id` may execute `req` at timestamp `now`.
    pub fn check(&mut self, client_id: u64, req: &Request, now: Instant) -> RateLimitDecision {
        if self.config.bypass_control_frames && req.priority() == RequestPriority::Control {
            return RateLimitDecision::Bypassed;
        }

        if self.buckets.len() >= self.config.max_tracked_clients
            && !self.buckets.contains_key(&client_id)
        {
            self.evict_idle(now);
            if self.buckets.len() >= self.config.max_tracked_clients {
                // Evict oldest seen bucket.
                if let Some((&oldest_id, _)) = self
                    .buckets
                    .iter()
                    .min_by_key(|(_, b)| b.last_seen)
                {
                    self.buckets.remove(&oldest_id);
                }
            }
        }

        let cfg = self.config;
        let bucket = self
            .buckets
            .entry(client_id)
            .or_insert_with(|| TokenBucket::new(cfg.burst_capacity, cfg.refill_per_sec, now));

        let cost = request_token_cost(req);
        let decision = bucket.try_consume(cost, now);
        if matches!(decision, RateLimitDecision::Throttled { .. }) {
            self.total_throttled += 1;
        }
        decision
    }

    /// Removes buckets that have been idle longer than `idle_eviction_ttl`.
    pub fn evict_idle(&mut self, now: Instant) -> usize {
        let ttl = self.config.idle_eviction_ttl;
        let before = self.buckets.len();
        self.buckets
            .retain(|_, b| now.saturating_duration_since(b.last_seen) < ttl);
        before - self.buckets.len()
    }

    /// Removes a specific disconnected client's bucket.
    pub fn remove_client(&mut self, client_id: u64) {
        self.buckets.remove(&client_id);
    }

    pub fn tracked_clients(&self) -> usize {
        self.buckets.len()
    }

    pub fn total_throttled(&self) -> u64 {
        self.total_throttled
    }
}

impl Default for ClientQuotaTable {
    fn default() -> Self {
        Self::new(RateLimitConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bucket_throttles_burst_and_refills() {
        let t0 = Instant::now();
        let mut table = ClientQuotaTable::new(RateLimitConfig {
            burst_capacity: 3.0,
            refill_per_sec: 2.0,
            bypass_control_frames: true,
            idle_eviction_ttl: Duration::from_secs(60),
            max_tracked_clients: 16,
        });

        assert!(table.check(1, &Request::GetStatus, t0).is_allowed());
        assert!(table.check(1, &Request::GetStatus, t0).is_allowed());
        assert!(table.check(1, &Request::GetStatus, t0).is_allowed());
        let fourth = table.check(1, &Request::GetStatus, t0);
        assert!(matches!(fourth, RateLimitDecision::Throttled { retry_after_ms: 500 }));

        // Control frames bypass limits even while throttled.
        assert_eq!(table.check(1, &Request::Ping, t0), RateLimitDecision::Bypassed);

        // After 500ms at 2 tokens/sec, 1 token is available again.
        let t1 = t0 + Duration::from_millis(500);
        assert!(table.check(1, &Request::GetStatus, t1).is_allowed());
    }

    #[test]
    fn idle_eviction_cleans_stale_buckets() {
        let t0 = Instant::now();
        let mut table = ClientQuotaTable::new(RateLimitConfig {
            idle_eviction_ttl: Duration::from_secs(5),
            ..RateLimitConfig::default()
        });
        table.check(10, &Request::GetStatus, t0);
        table.check(20, &Request::GetStatus, t0 + Duration::from_secs(4));
        let evicted = table.evict_idle(t0 + Duration::from_secs(6));
        assert_eq!(evicted, 1);
        assert_eq!(table.tracked_clients(), 1);
    }
}
