use crate::{
    logging::LOGGER,
    middleware::MiddlewareNext,
    services::{configuration::ConfigurationService, routing::RoutingService, service_provider::ServiceProviderScope},
};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

pub(crate) async fn serve_listeners<S, F>(
    listeners: Vec<TcpListener>,
    scheme: &str,
    app_service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    prepare_stream: impl Fn(TcpStream) -> F + Sync,
) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: Future<Output = std::io::Result<S>> + Send + 'static,
{
    let routing_service = app_service_provider.get_service::<RoutingService>().await;
    let hypercfg = {
        let configuration_service = app_service_provider.get_service::<ConfigurationService>().await;
        configuration_service.get::<crate::configuration::HyperConfig>()
    };
    #[cfg(panic = "unwind")]
    super::super::handle_error::HandleError::install_request_panic_hook();
    futures::future::try_join_all(listeners.into_iter().map(|listener| {
        let prepare_stream = &prepare_stream;
        let app_service_provider = app_service_provider.clone();
        let middleware_pipeline = middleware_pipeline.clone();
        let routing_service = routing_service.clone();
        let hypercfg = hypercfg.clone();
        async move {
            // Dropping the listener future aborts its connections, so a stopped host closes them.
            let mut connections = JoinSet::new();
            loop {
                let accepted = tokio::select! {
                    accepted = listener.accept() => accepted,
                    completed = connections.join_next(), if !connections.is_empty() => {
                        if let Some(Err(error)) = completed {
                            LOGGER::error(format!("{scheme} connection task failed: {error}"));
                        }
                        continue;
                    }
                };
                match accepted {
                    Ok((stream, _)) => {
                        let (client_addr, local_addr) = match (stream.peer_addr(), stream.local_addr()) {
                            (Ok(c), Ok(l)) => (c, l),
                            (Err(e), _) | (_, Err(e)) => {
                                LOGGER::warn(format!("Failed to read socket address, dropping connection: {}", e));
                                continue;
                            }
                        };
                        let app_service_provider = app_service_provider.clone();
                        let middleware_pipeline = middleware_pipeline.clone();
                        let routing_service = routing_service.clone();
                        let hypercfg = hypercfg.capture().unwrap_or_default();
                        let stream = prepare_stream(stream);
                        connections.spawn(async move {
                            let stream = match stream.await {
                                Ok(stream) => stream,
                                Err(error) => {
                                    LOGGER::warn(format!("TLS handshake failed with {client_addr}: {error}"));
                                    return;
                                }
                            };
                            if let Err(e) = super::hyper_service::hyper_service(stream, client_addr, local_addr, app_service_provider, middleware_pipeline, routing_service, hypercfg).await {
                                LOGGER::error(format!("Error occurred: {}", e));
                            }
                        });
                    }
                    Err(error) => {
                        match error.kind() {
                            std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe => {
                                LOGGER::warn(format!("{scheme} connection aborted: {error}"));
                            }
                            _ => {
                                LOGGER::error(format!("Failed to accept {scheme} connection: {error}"));
                            }
                        }
                        continue;
                    }
                }
            }
            #[allow(unreachable_code)]
            Ok::<(), std::io::Error>(())
        }
    }))
    .await?;
    Ok(())
}
