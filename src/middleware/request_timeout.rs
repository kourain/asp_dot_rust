use crate::{Application, configuration::RequestTimeoutConfiguration, dependency_injection::CfgRequire, http_context::HttpContext, logging::LOGGER, macros::middleware, middleware::MiddlewareNext};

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
    async fn invoke_async(&self, http_context: &mut HttpContext) {
        LOGGER::debug("RequestTimeoutMiddleware: Checking request timeout");
        let timeout = std::time::Duration::from_secs(self.request_timeout_config.timeout_seconds);
        #[cfg(feature = "websocket")]
        let timed_out = {
            let upgraded = http_context.response.track_upgrade();
            let mut pipeline = self.next.next_async(http_context);
            let timed_out = tokio::time::timeout(timeout, &mut pipeline).await.is_err();
            if timed_out && upgraded.load(std::sync::atomic::Ordering::Acquire) {
                pipeline.await;
                return;
            }
            timed_out
        };
        #[cfg(not(feature = "websocket"))]
        let timed_out = tokio::time::timeout(timeout, self.next.next_async(http_context)).await.is_err();
        if timed_out {
            LOGGER::warn("Request timed out");
            if http_context.response.has_started() {
                // the status is already sent, the only way to tell the client is to break the stream
                http_context.abort();
            } else {
                http_context.response.reset_error(http::StatusCode::REQUEST_TIMEOUT);
            }
        }
    }
}
impl Application {
    pub fn use_request_timeout(&mut self) -> &mut Self {
        self.use_middleware::<RequestTimeoutMiddleware>();
        self
    }
}
