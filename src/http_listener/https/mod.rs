mod tls_config;

use crate::{
    http_listener::{hyper::hyper_server::serve_listeners, listener::bind_listeners},
    middleware::MiddlewareNext,
    services::service_provider::ServiceProviderScope,
};
use rustls::ServerConfig;
use std::{
    collections::HashSet,
    net::IpAddr,
    sync::{Arc, atomic::AtomicUsize},
};
use tokio_rustls::TlsAcceptor;

pub(crate) use tls_config::build_tls_server_config;

pub(crate) async fn start_https_listener(
    ips: &HashSet<IpAddr>,
    https_ports: HashSet<u16>,
    app_service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    tls_config: Arc<ServerConfig>,
    open_sockets: &Arc<AtomicUsize>,
) -> std::io::Result<()> {
    let acceptor = TlsAcceptor::from(tls_config);

    let listeners = bind_listeners(ips, https_ports, "HTTPS").await?;
    serve_listeners(listeners, "HTTPS", app_service_provider, middleware_pipeline, open_sockets, |stream| acceptor.accept(stream)).await
}
