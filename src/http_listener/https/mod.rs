mod tls_config;

use crate::{
    http_listener::{hyper::{ServerLimits, hyper_server::serve_listeners}, listener::bind_listeners},
    middleware::MiddlewareNext,
    services::service_provider::ServiceProviderScope,
};
use rustls::ServerConfig;
use std::{collections::HashSet, net::IpAddr, sync::Arc};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

pub(crate) use tls_config::build_tls_server_config;

pub(crate) async fn start_https_listener(
    ips: &HashSet<IpAddr>,
    https_ports: HashSet<u16>,
    app_service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    tls_config: Arc<ServerConfig>,
    limits: &ServerLimits,
    stopping: CancellationToken,
) -> std::io::Result<()> {
    let acceptor = TlsAcceptor::from(tls_config);

    let listeners = bind_listeners(ips, https_ports, "HTTPS").await?;
    serve_listeners(listeners, http::uri::Scheme::HTTPS, app_service_provider, middleware_pipeline, limits, stopping, |stream| acceptor.accept(stream)).await
}
