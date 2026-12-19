#[cfg(feature = "controller")]
use crate::{
    controller::{InvalidModelStateResponseFactory, RoutingError},
    http_context::content_type_media,
};
#[cfg(feature = "controller")]
use http::Method;
use http::{StatusCode, header::ALLOW};

use crate::{
    AspResult,
    dependency_injection::DependencyInjectableMiddleware,
    http_context::{HttpContext, HttpHeaderExt, HttpResponse},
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
                        let result = {
                            let mut controller = activator_async(http_context.transfer_to_controller()).await;
                            controller.routing(action_name).await
                        };
                        match result {
                            Ok(None) => return Ok(()),
                            Ok(Some(result)) => {
                                let context: &mut crate::http_context::HttpContextValue = http_context;
                                crate::controller::write_result(&context.request.headers, &mut context.response, result).await;
                            }
                            Err(RoutingError::InvalidModel(model_state)) => {
                                // The last registration counts, as for any other service.
                                let factories = http_context.service_provider.get_services::<dyn InvalidModelStateResponseFactory>().await;
                                let factory = factories.last().expect("only a factory makes the binders collect errors");
                                let result = factory.create(http_context, model_state);
                                let context: &mut crate::http_context::HttpContextValue = http_context;
                                crate::controller::write_result(&context.request.headers, &mut context.response, result).await;
                            }
                            Err(RoutingError::Bind(error)) => {
                                let status = error.status_code_for(&http_context.request.method);
                                let response = &mut http_context.response;
                                response.status_code = status;
                                response.body = error.to_string().into_bytes();
                                response.headers.set_content_type("text/plain");
                                response.headers.set_content_length(response.body.len());
                            }
                            Err(RoutingError::ActionNotFound) => set_status_response(&mut http_context.response, StatusCode::NOT_FOUND),
                            Err(RoutingError::Action(mut error)) => {
                                let context: &mut crate::http_context::HttpContextValue = http_context;
                                match error.take_action_result() {
                                    Some(result) if !context.response.has_started() => {
                                        crate::controller::write_result(&context.request.headers, &mut context.response, result).await;
                                    }
                                    _ => return Err(error),
                                }
                            }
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
