use crate::http_listener::hyper::RequestLifetime;
use crate::{
    Application, AspResult, configuration::RequestTimeoutConfiguration, dependency_injection::CfgRequire, http_context::HttpContext, logging::LOGGER, macros::middleware, middleware::MiddlewareNext,
};

pub struct RequestTimeoutMiddleware {
    next: MiddlewareNext,
    request_timeout_config: CfgRequire<RequestTimeoutConfiguration>,
}
#[middleware]
impl RequestTimeoutMiddleware {
    fn new(next: MiddlewareNext, request_timeout_cfg: CfgRequire<RequestTimeoutConfiguration>) -> RequestTimeoutMiddleware {
        Self {
            next,
            request_timeout_config: request_timeout_cfg,
        }
    }
    async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        LOGGER::debug("RequestTimeoutMiddleware: Checking request timeout");
        let timeout = std::time::Duration::from_secs(self.request_timeout_config.timeout_seconds);
        let lifetime = http_context.response.lifetime.clone();
        let outcome = with_timeout(&lifetime, timeout, self.next.next_async(http_context)).await;
        if let Ok(result) = outcome {
            return result;
        }

        timeout_response(http_context);
        Ok(())
    }
}

/// Once upgraded, socket liveness is governed by WebSocket timeouts.
pub(super) async fn with_timeout<F: Future>(lifetime: &RequestLifetime, duration: std::time::Duration, work: F) -> Result<F::Output, tokio::time::error::Elapsed> {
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

pub(super) fn timeout_response(http_context: &mut HttpContext) {
    LOGGER::warn("Request timed out");
    if http_context.response.has_started() {
        http_context.abort();
    } else {
        http_context.response.reset_error(http::StatusCode::REQUEST_TIMEOUT);
    }
}

impl Application {
    pub fn use_request_timeout(&mut self) -> &mut Self {
        self.use_middleware::<RequestTimeoutMiddleware>();
        self
    }
}
