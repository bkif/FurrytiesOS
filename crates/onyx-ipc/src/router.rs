//! Middleware-capable IPC request router with per-method latency histograms,
//! correlation metrics, request interceptors, and error rate telemetry.

use crate::protocol::{Request, Response};
use crate::server::{HandlerFuture, RequestHandler};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// Fixed log-scale latency buckets (microseconds) for zero-allocation percentiles.
pub const LATENCY_BUCKETS_US: [u64; 8] = [100, 500, 1_000, 5_000, 10_000, 50_000, 250_000, u64::MAX];

/// Per-method invocation and latency histogram record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MethodStats {
    pub calls: u64,
    pub errors: u64,
    pub total_latency_us: u64,
    pub max_latency_us: u64,
    pub buckets: [u64; 8],
}

impl MethodStats {
    pub fn record(&mut self, elapsed: Duration, is_error: bool) {
        let us = elapsed.as_micros().min(u64::MAX as u128) as u64;
        self.calls += 1;
        if is_error {
            self.errors += 1;
        }
        self.total_latency_us = self.total_latency_us.saturating_add(us);
        if us > self.max_latency_us {
            self.max_latency_us = us;
        }
        for (i, &bound) in LATENCY_BUCKETS_US.iter().enumerate() {
            if us <= bound {
                self.buckets[i] += 1;
                break;
            }
        }
    }

    pub fn avg_latency_us(&self) -> f64 {
        if self.calls == 0 {
            0.0
        } else {
            self.total_latency_us as f64 / self.calls as f64
        }
    }

    /// Estimates the upper-bound p95 latency bucket in microseconds.
    pub fn p95_bucket_us(&self) -> u64 {
        if self.calls == 0 {
            return 0;
        }
        let target = ((self.calls as f64) * 0.95).ceil() as u64;
        let mut cumulative = 0u64;
        for (i, &count) in self.buckets.iter().enumerate() {
            cumulative += count;
            if cumulative >= target {
                return LATENCY_BUCKETS_US[i];
            }
        }
        self.max_latency_us
    }
}

/// Runtime counters and per-method histograms for an [`IpcRouter`].
#[derive(Debug, Default)]
pub struct RouterMetrics {
    pub total_requests: AtomicU64,
    pub error_responses: AtomicU64,
    pub rejected_by_middleware: AtomicU64,
    per_method: RwLock<BTreeMap<&'static str, MethodStats>>,
}

impl RouterMetrics {
    pub fn snapshot(&self) -> (u64, u64) {
        (
            self.total_requests.load(Ordering::Relaxed),
            self.error_responses.load(Ordering::Relaxed),
        )
    }

    pub fn record_method(&self, method: &'static str, elapsed: Duration, is_error: bool) {
        if let Ok(mut guard) = self.per_method.write() {
            guard.entry(method).or_default().record(elapsed, is_error);
        }
    }

    pub fn method_snapshot(&self) -> BTreeMap<&'static str, MethodStats> {
        self.per_method
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

/// Decision returned by a synchronous [`RouterMiddleware`] hook.
#[derive(Debug, Clone, PartialEq)]
pub enum MiddlewareAction {
    Continue,
    ShortCircuit(Response),
}

/// Pluggable request middleware invoked prior to inner [`RequestHandler`] dispatch.
pub trait RouterMiddleware: Send + Sync + 'static {
    fn before_request(&self, req: &Request) -> MiddlewareAction;
}

/// Middleware that rejects mutating RPCs when the daemon is in read-only maintenance mode.
#[derive(Debug, Default)]
pub struct ReadOnlyGuard {
    enabled: std::sync::atomic::AtomicBool,
}

impl ReadOnlyGuard {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled: std::sync::atomic::AtomicBool::new(enabled),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }
}

impl RouterMiddleware for ReadOnlyGuard {
    fn before_request(&self, req: &Request) -> MiddlewareAction {
        if self.enabled.load(Ordering::Relaxed) && req.is_mutating() {
            MiddlewareAction::ShortCircuit(Response::Error(format!(
                "daemon is in read-only maintenance mode; '{}' rejected",
                req.method_name()
            )))
        } else {
            MiddlewareAction::Continue
        }
    }
}

/// Wraps a [`RequestHandler`] with middleware hooks, request counting,
/// error tracking, and per-method latency histograms.
pub struct IpcRouter<H> {
    inner: Arc<H>,
    metrics: Arc<RouterMetrics>,
    middlewares: Vec<Arc<dyn RouterMiddleware>>,
}

impl<H: RequestHandler> IpcRouter<H> {
    pub fn new(inner: Arc<H>) -> Self {
        Self {
            inner,
            metrics: Arc::new(RouterMetrics::default()),
            middlewares: Vec::new(),
        }
    }

    pub fn with_middleware<M: RouterMiddleware>(mut self, middleware: Arc<M>) -> Self {
        self.middlewares.push(middleware);
        self
    }

    pub fn metrics(&self) -> Arc<RouterMetrics> {
        Arc::clone(&self.metrics)
    }
}

impl<H: RequestHandler> RequestHandler for IpcRouter<H> {
    fn handle(&self, req: Request) -> HandlerFuture {
        let inner = Arc::clone(&self.inner);
        let metrics = Arc::clone(&self.metrics);
        let middlewares = self.middlewares.clone();
        let method = req.method_name();
        metrics.total_requests.fetch_add(1, Ordering::Relaxed);

        Box::pin(async move {
            let started = Instant::now();
            for mw in &middlewares {
                if let MiddlewareAction::ShortCircuit(resp) = mw.before_request(&req) {
                    metrics.rejected_by_middleware.fetch_add(1, Ordering::Relaxed);
                    let is_err = resp.is_error();
                    if is_err {
                        metrics.error_responses.fetch_add(1, Ordering::Relaxed);
                    }
                    metrics.record_method(method, started.elapsed(), is_err);
                    return resp;
                }
            }

            let resp = inner.handle(req).await;
            let is_err = resp.is_error();
            if is_err {
                metrics.error_responses.fetch_add(1, Ordering::Relaxed);
            }
            metrics.record_method(method, started.elapsed(), is_err);
            resp
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PerformanceProfile;

    #[tokio::test]
    async fn router_records_histograms_and_enforces_readonly_guard() {
        let guard = Arc::new(ReadOnlyGuard::new(true));
        let handler = Arc::new(|req: Request| async move {
            match req {
                Request::Ping => Response::Pong { uptime_secs: 7 },
                Request::SetProfile(_) => Response::Ok,
                _ => Response::Error("unknown".into()),
            }
        });
        let router = IpcRouter::new(handler).with_middleware(Arc::clone(&guard));

        let ok = router.handle(Request::Ping).await;
        assert_eq!(ok, Response::Pong { uptime_secs: 7 });

        let blocked = router
            .handle(Request::SetProfile(PerformanceProfile::Gaming))
            .await;
        assert!(blocked.is_error());
        assert_eq!(router.metrics().rejected_by_middleware.load(Ordering::Relaxed), 1);

        guard.set_enabled(false);
        let allowed = router
            .handle(Request::SetProfile(PerformanceProfile::Gaming))
            .await;
        assert_eq!(allowed, Response::Ok);

        let methods = router.metrics().method_snapshot();
        assert_eq!(methods["sys.ping"].calls, 1);
        assert_eq!(methods["profile.set"].calls, 2);
        assert_eq!(methods["profile.set"].errors, 1);
    }
}
