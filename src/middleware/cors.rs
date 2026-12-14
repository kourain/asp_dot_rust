use crate::{
    Application,
    configuration::CorsConfiguration,
    dependency_injection::{CfgOption, CfgRequire, Serv},
    http_context::{HttpContext, HttpHeaderExt, append_vary},
    macros::middleware,
    AspResult,
    middleware::MiddlewareNext,
};
use http::header;

pub struct CorsMiddleware {
    next: MiddlewareNext,
    routing_service: Serv<crate::services::routing::RoutingService>,
    configuration: CfgRequire<CorsConfiguration>,
}
#[middleware]
impl CorsMiddleware {
    pub fn new(next: MiddlewareNext, routing_service: Serv<crate::services::routing::RoutingService>, configuration: CfgOption<CorsConfiguration>) -> Self {
        let configuration = configuration.unwrap_or_default();
        assert!(!(configuration.allow_credentials && configuration.allowed_origins.contains("*")), "CORS credentials require explicit allowed origins");
        Self {
            next,
            routing_service,
            configuration,
        }
    }
    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        {
            append_vary(&mut http_context.response.headers, "Origin");
            let request_origin = http_context.request.headers.origin();

            let Some(origin) = request_origin else {
                return self.next.next_async(http_context).await;
            };

            if !self.configuration.is_origin_allowed(&origin) {
                http_context.response.status_code = http::StatusCode::FORBIDDEN;
                http_context.response.body = http::StatusCode::FORBIDDEN.canonical_reason().unwrap_or("Forbidden").as_bytes().to_vec();
                return Ok(());
            }

            let allow_origin = if self.configuration.is_origin_allowed(&origin) { &origin } else { "" };
            let policy = &self.configuration.allowed_methods;
            let methods = match self.routing_service.get_allowed_methods(http_context.request.raw_path()) {
                None => Vec::new(),
                Some(methods) if methods.is_empty() => policy.iter().map(|m| m.as_str()).collect(),
                Some(methods) => policy.iter().filter(|m| methods.contains(*m)).map(|m| m.as_str()).collect(),
            };

            http_context.response.headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, allow_origin.parse().unwrap());
            http_context.response.headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                methods.join(", ").parse().unwrap(),
            );
            http_context.response.headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                self.configuration.allowed_headers.iter().cloned().collect::<Vec<_>>().join(", ").parse().unwrap(),
            );
            if !self.configuration.exposed_headers.is_empty() {
                http_context.response.headers.insert(
                    header::ACCESS_CONTROL_EXPOSE_HEADERS,
                    self.configuration.exposed_headers.iter().cloned().collect::<Vec<_>>().join(", ").parse().unwrap(),
                );
            }
            if self.configuration.allow_credentials {
                http_context.response.headers.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, "true".parse().unwrap());
            }
            if http_context.request.method == http::Method::OPTIONS && http_context.request.headers.contains_key(header::ACCESS_CONTROL_REQUEST_METHOD) {
                http_context.response.headers.insert_str("Access-Control-Max-Age", self.configuration.max_age.to_string());
                http_context.response.status_code = http::StatusCode::NO_CONTENT;
                return Ok(());
            }
        }
        self.next.next_async(http_context).await
    }
}
impl Application {
    pub fn use_cors(&mut self) -> &mut Self {
        self.use_middleware::<CorsMiddleware>();
        self
    }
}
