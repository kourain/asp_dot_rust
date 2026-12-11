#[cfg(feature = "controller")]
use crate::{controller::{BindError, RoutingError}, http_context::content_type_media, logging::LOGGER};
#[cfg(feature = "controller")]
use http::{HeaderMap, Method};
use http::{StatusCode, header::ALLOW};

use crate::{
    dependency_injection::DependencyInjectableMiddleware,
    http_context::{HttpContext, HttpHeaderExt, HttpResponse},
    AspResult,
    middleware::{Middleware, MiddlewareNext},
    services::{
        routing::RoutingResult::{Found, MethodNotAllowed, NotFound},
        service_provider::ServiceProviderScope,
    },
};

/// Invokes the matched action and writes its result into the response.
pub struct RoutingMiddleware;

fn set_status_response(response: &mut HttpResponse, status: StatusCode) {
    response.status_code = status;
    response.body = status.canonical_reason().unwrap_or_default().as_bytes().to_vec();
}

#[async_trait::async_trait]
impl DependencyInjectableMiddleware for RoutingMiddleware {
    async fn inject(_: &ServiceProviderScope, _: MiddlewareNext) -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl Middleware for RoutingMiddleware {
    async fn inject_invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        match &http_context.request.routing_info.route_info {
            Found(route) => {
                let route = route.clone();
                match &route.activator {
                    crate::services::routing::EndpointActivator::ApplicationRoute(handler) => {
                        handler(http_context).await;
                    }
                    #[cfg(feature = "controller")]
                    crate::services::routing::EndpointActivator::Controller(activator_async) => {
                        let is_query = http_context.request.method == Method::QUERY;
                        if is_query && content_type_media(&http_context.request.headers).is_none() {
                            set_status_response(&mut http_context.response, StatusCode::BAD_REQUEST);
                            return Ok(());
                        }

                        let action_name = route.action_name;
                        let mut controller = activator_async(http_context.clone()).await;
                        match controller.routing(action_name).await {
                            Ok(result) => {
                                if http_context.response.has_finished() {
                                    return Ok(());
                                }
                                if !http_context.response.has_started() {
                                    let status_code = result.status_code();
                                    let mut headers = HeaderMap::new();
                                    result.write_header(&mut headers);
                                    let response = &mut http_context.response;
                                    response.status_code = status_code;
                                    response.headers.extend(headers);
                                }
                                let context: &mut crate::http_context::HttpContextValue = http_context;
                                let response = &mut context.response;
                                response.body.clear();
                                let written = result.write_body_async(&context.request.headers, response).await;
                                drop(result);
                                if let Err(error) = written {
                                    LOGGER::debug(format!("Action result body not fully written: {error}"));
                                    if response.has_started() {
                                        response.abort();
                                    } else {
                                        set_status_response(response, StatusCode::INTERNAL_SERVER_ERROR);
                                    }
                                }
                                response.set_buffered_content_length();
                            }
                            Err(RoutingError::Bind(error)) => {
                                let response = &mut http_context.response;
                                response.status_code = match &error {
                                    BindError::UnsupportedMediaType(_) if is_query => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                                    _ => error.status_code(),
                                };
                                response.body = error.to_string().into_bytes();
                                response.headers.set_content_type("text/plain");
                                response.headers.set_content_length(response.body.len());
                            }
                            Err(RoutingError::ActionNotFound) => set_status_response(&mut http_context.response, StatusCode::NOT_FOUND),
                            Err(RoutingError::Action(error)) => return Err(error),
                        }
                    }
                };
            }
            MethodNotAllowed(allowed_methods) => {
                let allow = allowed_methods.iter().map(|m| m.as_str()).collect::<Vec<_>>().join(", ");
                let response = &mut http_context.response;
                set_status_response(response, StatusCode::METHOD_NOT_ALLOWED);
                response.headers.insert_str(ALLOW, allow);
            }
            NotFound => set_status_response(&mut http_context.response, StatusCode::NOT_FOUND),
        }
        Ok(())
    }
}
