//! Jittered exponential backoff, connection lifecycle state machine,
//! circuit breaker, and heartbeat RTT tracker for `IpcClient`.

use std::time::{Duration, Instant};

/// Connection lifecycle phase exposed for UI banners and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionLifecycle {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    CircuitOpen,
    Closed,
}

/// Configuration for jittered exponential reconnect backoff and circuit breaking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackoffPolicy {
    pub initial_delay: Duration,
    pub max_delay: Duration,
    pub multiplier: f64,
    /// Fractional jitter ratio in `0.0..=0.5` (e.g., `0.25` = ±25% full jitter).
    pub jitter_ratio: f64,
    /// Consecutive failures before entering [`CircuitState::Open`].
    pub circuit_failure_threshold: u32,
    /// Cooldown duration while circuit breaker stays open before a half-open probe.
    pub circuit_cooldown: Duration,
}

impl Default for BackoffPolicy {
    fn default() -> Self {
        Self {
            initial_delay: Duration::from_millis(120),
            max_delay: Duration::from_secs(5),
            multiplier: 1.8,
            jitter_ratio: 0.25,
            circuit_failure_threshold: 8,
            circuit_cooldown: Duration::from_secs(10),
        }
    }
}

/// Circuit breaker state protecting tight reconnect loops when `furrytiesd` is stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open { opened_at: Instant },
    HalfOpen,
}

/// Deterministic xorshift64 PRNG for zero-dependency backoff jitter.
#[derive(Debug, Clone, Copy)]
struct XorShift64(u64);

impl XorShift64 {
    fn seeded(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Returns a uniform float in `[-1.0, 1.0]`.
    fn next_signed_unit(&mut self) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64);
        u * 2.0 - 1.0
    }
}

/// Reconnect backoff and circuit breaker state machine.
#[derive(Debug, Clone)]
pub struct ReconnectState {
    policy: BackoffPolicy,
    rng: XorShift64,
    consecutive_failures: u32,
    total_attempts: u64,
    total_successes: u64,
    lifecycle: ConnectionLifecycle,
    circuit: CircuitState,
    last_connected_at: Option<Instant>,
    last_error: Option<String>,
}

impl ReconnectState {
    pub fn new(policy: BackoffPolicy) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xA5A5_5A5A_1234_5678);
        Self::with_seed(policy, seed)
    }

    pub fn with_seed(policy: BackoffPolicy, seed: u64) -> Self {
        Self {
            policy,
            rng: XorShift64::seeded(seed),
            consecutive_failures: 0,
            total_attempts: 0,
            total_successes: 0,
            lifecycle: ConnectionLifecycle::Disconnected,
            circuit: CircuitState::Closed,
            last_connected_at: None,
            last_error: None,
        }
    }

    /// Marks the start of a connection attempt.
    pub fn begin_attempt(&mut self) {
        self.total_attempts += 1;
        if self.consecutive_failures == 0 {
            self.lifecycle = ConnectionLifecycle::Connecting;
        } else {
            self.lifecycle = ConnectionLifecycle::Reconnecting {
                attempt: self.consecutive_failures,
            };
        }
    }

    /// Resets failure streak and closes the circuit breaker after a successful handshake.
    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.total_successes += 1;
        self.circuit = CircuitState::Closed;
        self.lifecycle = ConnectionLifecycle::Connected;
        self.last_connected_at = Some(Instant::now());
        self.last_error = None;
    }

    /// Records a connection or transport failure and returns the next jittered wait duration.
    pub fn record_failure(&mut self, reason: impl Into<String>) -> Duration {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.last_error = Some(reason.into());

        if self.consecutive_failures >= self.policy.circuit_failure_threshold {
            self.circuit = CircuitState::Open {
                opened_at: Instant::now(),
            };
            self.lifecycle = ConnectionLifecycle::CircuitOpen;
            return self.apply_jitter(self.policy.circuit_cooldown);
        }

        self.lifecycle = ConnectionLifecycle::Reconnecting {
            attempt: self.consecutive_failures,
        };
        let exp = self
            .policy
            .multiplier
            .powi((self.consecutive_failures.saturating_sub(1)).min(20) as i32);
        let base_secs = (self.policy.initial_delay.as_secs_f64() * exp)
            .min(self.policy.max_delay.as_secs_f64());
        self.apply_jitter(Duration::from_secs_f64(base_secs))
    }

    /// Evaluates whether a probe attempt is currently allowed (advancing Open -> HalfOpen).
    pub fn can_attempt(&mut self, now: Instant) -> bool {
        match self.circuit {
            CircuitState::Closed | CircuitState::HalfOpen => true,
            CircuitState::Open { opened_at } => {
                if now.saturating_duration_since(opened_at) >= self.policy.circuit_cooldown {
                    self.circuit = CircuitState::HalfOpen;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Marks the client permanently shut down.
    pub fn mark_closed(&mut self) {
        self.lifecycle = ConnectionLifecycle::Closed;
    }

    pub fn lifecycle(&self) -> ConnectionLifecycle {
        self.lifecycle
    }

    pub fn circuit_state(&self) -> CircuitState {
        self.circuit
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    pub fn total_attempts(&self) -> u64 {
        self.total_attempts
    }

    pub fn total_successes(&self) -> u64 {
        self.total_successes
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn apply_jitter(&mut self, base: Duration) -> Duration {
        let ratio = self.policy.jitter_ratio.clamp(0.0, 0.5);
        if ratio <= f64::EPSILON {
            return base;
        }
        let delta = self.rng.next_signed_unit() * ratio;
        let scaled = (base.as_secs_f64() * (1.0 + delta)).max(0.005);
        Duration::from_secs_f64(scaled)
    }
}

/// Tracks periodic IPC heartbeat pings, EWMA RTT latency, and liveness timeouts.
#[derive(Debug, Clone)]
pub struct HeartbeatMonitor {
    interval: Duration,
    max_missed: u32,
    missed: u32,
    last_rtt_ms: Option<f64>,
    ewma_rtt_ms: Option<f64>,
    pongs_received: u64,
    last_sent_at: Option<Instant>,
}

impl HeartbeatMonitor {
    pub fn new(interval: Duration, max_missed: u32) -> Self {
        Self {
            interval,
            max_missed: max_missed.max(1),
            missed: 0,
            last_rtt_ms: None,
            ewma_rtt_ms: None,
            pongs_received: 0,
            last_sent_at: None,
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn on_ping_sent(&mut self, now: Instant) {
        self.last_sent_at = Some(now);
    }

    /// Records a heartbeat acknowledgement and updates the EWMA RTT (`alpha = 0.25`).
    pub fn on_pong_received(&mut self, rtt: Duration) {
        let rtt_ms = rtt.as_secs_f64() * 1000.0;
        self.missed = 0;
        self.pongs_received += 1;
        self.last_rtt_ms = Some(rtt_ms);
        self.ewma_rtt_ms = Some(match self.ewma_rtt_ms {
            Some(prev) => prev * 0.75 + rtt_ms * 0.25,
            None => rtt_ms,
        });
    }

    /// Records a missed heartbeat deadline. Returns `true` if the connection should be dropped.
    pub fn on_timeout(&mut self) -> bool {
        self.missed = self.missed.saturating_add(1);
        self.missed >= self.max_missed
    }

    pub fn reset(&mut self) {
        self.missed = 0;
        self.last_sent_at = None;
    }

    pub fn last_rtt_ms(&self) -> Option<f64> {
        self.last_rtt_ms
    }

    pub fn avg_rtt_ms(&self) -> Option<f64> {
        self.ewma_rtt_ms
    }

    pub fn missed_count(&self) -> u32 {
        self.missed
    }

    pub fn pongs_received(&self) -> u64 {
        self.pongs_received
    }
}

impl Default for HeartbeatMonitor {
    fn default() -> Self {
        Self::new(Duration::from_secs(5), 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential_backoff_grows_and_opens_circuit() {
        let policy = BackoffPolicy {
            initial_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(2),
            multiplier: 2.0,
            jitter_ratio: 0.2,
            circuit_failure_threshold: 4,
            circuit_cooldown: Duration::from_secs(5),
        };
        let mut state = ReconnectState::with_seed(policy, 42);
        let d1 = state.record_failure("econnrefused");
        let d2 = state.record_failure("econnrefused");
        let d3 = state.record_failure("econnrefused");
        assert!(d1 >= Duration::from_millis(80) && d1 <= Duration::from_millis(120));
        assert!(d2 >= Duration::from_millis(160) && d2 <= Duration::from_millis(240));
        assert!(d3 >= Duration::from_millis(320) && d3 <= Duration::from_millis(480));
        assert_eq!(state.circuit_state(), CircuitState::Closed);

        let d4 = state.record_failure("still down");
        assert!(matches!(state.circuit_state(), CircuitState::Open { .. }));
        assert_eq!(state.lifecycle(), ConnectionLifecycle::CircuitOpen);
        assert!(d4 >= Duration::from_secs(4));

        state.record_success();
        assert_eq!(state.lifecycle(), ConnectionLifecycle::Connected);
        assert_eq!(state.consecutive_failures(), 0);
    }

    #[test]
    fn heartbeat_ewma_and_missed_threshold() {
        let mut hb = HeartbeatMonitor::new(Duration::from_secs(2), 2);
        hb.on_pong_received(Duration::from_millis(10));
        hb.on_pong_received(Duration::from_millis(14));
        assert!((hb.last_rtt_ms().unwrap() - 14.0).abs() < 0.01);
        assert!((hb.avg_rtt_ms().unwrap() - 11.0).abs() < 0.01);

        assert!(!hb.on_timeout());
        assert!(hb.on_timeout());
        hb.reset();
        assert_eq!(hb.missed_count(), 0);
    }
}
