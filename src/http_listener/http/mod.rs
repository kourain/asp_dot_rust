use std::{collections::HashSet, net::IpAddr, sync::Arc};

use crate::{http_listener::{hyper::hyper_server::serve_listeners, listener::bind_listeners}, middleware::MiddlewareNext, services::service_provider::ServiceProviderScope};


pub(crate) async fn start_http_listener(ips: &HashSet<IpAddr>, http_ports: HashSet<u16>, app_service_provider: Arc<ServiceProviderScope>, middleware_pipeline: MiddlewareNext) -> std::io::Result<()> {
    let listeners = bind_listeners(ips, http_ports, "HTTP").await?;
    serve_listeners(listeners, "HTTP", app_service_provider, middleware_pipeline, |stream| std::future::ready(Ok(stream))).await
}
