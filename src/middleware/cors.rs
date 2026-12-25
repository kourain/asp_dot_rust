use crate::{
    Application,
    configuration::CorsConfiguration,
    dependency_injection::{CfgOption, CfgRequire, Serv},
    http_context::{HttpContext, append_vary},
    macros::middleware,
    AspResult,
    middleware::MiddlewareNext,
};
use http::{HeaderValue, header};

pub struct CorsMiddleware {
    next: MiddlewareNext,
    routing_service: Serv<crate::services::routing::RoutingService>,
    configuration: CfgRequire<CorsConfiguration>,
    allow_headers: HeaderValue,
    expose_headers: Option<HeaderValue>,
    max_age: HeaderValue,
}

/// Builds a header value from the configuration once, so an invalid entry fails when the pipeline is built.
fn header_list(name: &header::HeaderName, values: &std::collections::HashSet<String>) -> HeaderValue {
    let list = values.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
    HeaderValue::from_str(&list).unwrap_or_else(|_| panic!("CORS {name} contains an invalid header value: {list:?}"))
}

#[middleware]
impl CorsMiddleware {
    pub fn new(next: MiddlewareNext, routing_service: Serv<crate::services::routing::RoutingService>, configuration: CfgOption<CorsConfiguration>) -> Self {
        let configuration = configuration.unwrap_or_default();
        assert!(!(configuration.allow_credentials && configuration.allowed_origins.contains("*")), "CORS credentials require explicit allowed origins");
        Self {
            next,
            routing_service,
            allow_headers: header_list(&header::ACCESS_CONTROL_ALLOW_HEADERS, &configuration.allowed_headers),
            expose_headers: (!configuration.exposed_headers.is_empty()).then(|| header_list(&header::ACCESS_CONTROL_EXPOSE_HEADERS, &configuration.exposed_headers)),
            max_age: HeaderValue::from(configuration.max_age),
            configuration,
        }
    }
    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        {
            append_vary(&mut http_context.response.headers, "Origin");
            let is_preflight = http_context.request.method == http::Method::OPTIONS && http_context.request.headers.contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
            if let Some(origin) = http_context.request.headers.get(header::ORIGIN).cloned() {
                // Like ASP.NET Core, a disallowed origin gets no CORS headers and the browser blocks the response.
                // The request itself continues, so same-origin requests that send Origin still work.
                if origin.to_str().is_ok_and(|origin| self.configuration.is_origin_allowed(origin)) {
                    let policy = &self.configuration.allowed_methods;
                    let methods = match self.routing_service.get_allowed_methods(http_context.request.raw_path()) {
                        Some(methods) if !methods.is_empty() => policy.iter().filter(|m| methods.contains(*m)).map(|m| m.as_str()).collect(),
                        // An endpoint for any method, or a path that middleware can serve.
                        _ => policy.iter().map(|m| m.as_str()).collect::<Vec<_>>(),
                    };
                    // Browsers read "*" literally for credentialed requests and never let it cover Authorization,
                    // so a wildcard policy answers a preflight with the headers it asks for.
                    let requested_headers = http_context.request.headers.get(header::ACCESS_CONTROL_REQUEST_HEADERS).cloned();
                    let requested_headers = requested_headers.filter(|_| is_preflight && self.configuration.allowed_headers.contains("*"));
                    let headers = &mut http_context.response.headers;
                    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
                    // Method names are HTTP tokens, so the joined list is always a valid header value.
                    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_str(&methods.join(", ")).expect("HTTP methods are valid header values"));
                    if requested_headers.is_some() {
                        append_vary(headers, "Access-Control-Request-Headers");
                    }
                    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, requested_headers.unwrap_or_else(|| self.allow_headers.clone()));
                    if let Some(expose_headers) = &self.expose_headers {
                        headers.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, expose_headers.clone());
                    }
                    if self.configuration.allow_credentials {
                        headers.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
                    }
                    if is_preflight {
                        headers.insert(header::ACCESS_CONTROL_MAX_AGE, self.max_age.clone());
                    }
                }
                if is_preflight {
                    http_context.response.status_code = http::StatusCode::NO_CONTENT;
                    return Ok(());
                }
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
