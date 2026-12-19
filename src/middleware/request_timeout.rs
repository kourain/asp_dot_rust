use crate::http_listener::hyper::RequestLifetime;
use crate::{
    Application, AspResult,
    dependency_injection::DependencyInjectableMiddleware,
    http_context::HttpContext,
    logging::LOGGER,
    middleware::{Middleware, MiddlewareNext},
    services::{routing::ACTION_TIMEOUT_ATTRIBUTE, service_provider::ServiceProviderScope},
};
use std::time::Duration;

/// Limits the inner pipeline to the endpoint's `#[action_timeout(seconds)]`, or `HyperConfig.action_timeout`
/// when the endpoint has none. Zero disables the limit.
pub struct RequestTimeoutMiddleware {
    next: MiddlewareNext,
}

#[async_trait::async_trait]
impl DependencyInjectableMiddleware for RequestTimeoutMiddleware {
    async fn inject(_: &ServiceProviderScope, next: MiddlewareNext) -> Self {
        Self { next }
    }
}

#[async_trait::async_trait]
impl Middleware for RequestTimeoutMiddleware {
    async fn inject_invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        let timeout = http_context
            .get_endpoint()
            .and_then(|endpoint| endpoint.metadata.get::<u64>(ACTION_TIMEOUT_ATTRIBUTE))
            .map(Duration::from_secs)
            .unwrap_or(http_context.action_timeout);
        if timeout.is_zero() {
            return self.next.next_async(http_context).await;
        }
        let lifetime = http_context.response.lifetime.clone();
        if let Ok(outcome) = with_timeout(&lifetime, timeout, self.next.next_async(http_context)).await {
            return outcome;
        }
        // Dropping the pipeline returns the controller's exclusive context guard.
        lifetime.action_timed_out();
        LOGGER::warn("Request timed out");
        if http_context.response.has_started() {
            http_context.abort();
        } else {
            http_context.response.reset_error(http::StatusCode::REQUEST_TIMEOUT);
        }
        Ok(())
    }
}

/// Once upgraded, socket liveness is governed by WebSocket timeouts.
async fn with_timeout<F: Future>(lifetime: &RequestLifetime, duration: Duration, work: F) -> Result<F::Output, tokio::time::error::Elapsed> {
    tokio::pin!(work);
    let outcome = tokio::time::timeout(duration, &mut work).await;
    #[cfg(feature = "websocket")]
    if outcome.is_err() && lifetime.is_upgraded() {
        return Ok(work.await);
    }
    #[cfg(not(feature = "websocket"))]
    let _ = lifetime;
    outcome
}

impl Application {
    /// Applies the action timeout to the middleware registered after this call and the endpoint.
    pub fn use_request_timeout(&mut self) -> &mut Self {
        self.use_middleware::<RequestTimeoutMiddleware>();
        self
    }
}
