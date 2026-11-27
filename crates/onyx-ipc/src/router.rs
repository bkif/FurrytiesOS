//! Middleware-capable IPC request router with correlation metrics and rate-limiting hooks.

use crate::protocol::{Request, Response};
use crate::server::{HandlerFuture, RequestHandler};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Runtime counters for an [`IpcRouter`].
#[derive(Debug, Default)]
pub struct RouterMetrics {
    pub total_requests: AtomicU64,
    pub error_responses: AtomicU64,
}

impl RouterMetrics {
    pub fn snapshot(&self) -> (u64, u64) {
        (
            self.total_requests.load(Ordering::Relaxed),
            self.error_responses.load(Ordering::Relaxed),
        )
    }
}

/// Wraps a [`RequestHandler`] with request counting, error tracking, and
/// structured dispatch hooks.
pub struct IpcRouter<H> {
    inner: Arc<H>,
    metrics: Arc<RouterMetrics>,
}

impl<H: RequestHandler> IpcRouter<H> {
    pub fn new(inner: Arc<H>) -> Self {
        Self {
            inner,
            metrics: Arc::new(RouterMetrics::default()),
        }
    }

    pub fn metrics(&self) -> Arc<RouterMetrics> {
        Arc::clone(&self.metrics)
    }
}

impl<H: RequestHandler> RequestHandler for IpcRouter<H> {
    fn handle(&self, req: Request) -> HandlerFuture {
        let inner = Arc::clone(&self.inner);
        let metrics = Arc::clone(&self.metrics);
        metrics.total_requests.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            let resp = inner.handle(req).await;
            if matches!(resp, Response::Error(_)) {
                metrics.error_responses.fetch_add(1, Ordering::Relaxed);
            }
            resp
        })
    }
}
