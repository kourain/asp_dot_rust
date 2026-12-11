use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// Counters shared by all listeners and request scopes of one application.
#[derive(Default, Debug)]
pub struct ApplicationMetricService {
    /// Requests executing the middleware pipeline, including streamed responses.
    pub current_processing_request: AtomicUsize,
    /// Accepted sockets still open, including TLS handshakes and upgraded connections.
    pub current_client_connection: AtomicUsize,
}

pub(crate) struct MetricGuard {
    metrics: Arc<ApplicationMetricService>,
    current: fn(&ApplicationMetricService) -> &AtomicUsize,
}

#[asp_dot_rust_macros::inject]
impl ApplicationMetricService {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ApplicationMetricService {
    pub(crate) fn request(self: &Arc<Self>) -> MetricGuard {
        self.current_processing_request.fetch_add(1, Ordering::Relaxed);
        MetricGuard {
            metrics: self.clone(),
            current: |m| &m.current_processing_request,
        }
    }

    pub(crate) fn try_connection(self: &Arc<Self>, limit: usize) -> Option<MetricGuard> {
        self.current_client_connection
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| (current < limit).then(|| current + 1))
            .ok()?;
        Some(MetricGuard {
            metrics: self.clone(),
            current: |m| &m.current_client_connection,
        })
    }
}

impl Drop for MetricGuard {
    fn drop(&mut self) {
        (self.current)(&self.metrics).fetch_sub(1, Ordering::Relaxed);
    }
}
