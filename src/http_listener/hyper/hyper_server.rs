use crate::services::{ApplicationMetricService, application_metric_service::MetricGuard};
use crate::{
    logging::LOGGER,
    middleware::MiddlewareNext,
    services::{configuration::ConfigurationService, routing::RoutingService, service_provider::ServiceProviderScope},
};
use std::{
    io::{self, IoSlice},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

/// The socket owns its count through TLS negotiation and HTTP upgrades.
pub(crate) struct ClientConnection {
    stream: TcpStream,
    _guard: MetricGuard,
}

impl AsyncRead for ClientConnection {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for ClientConnection {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[IoSlice<'_>]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

pub(crate) async fn serve_listeners<S, F>(
    listeners: Vec<TcpListener>,
    scheme: &str,
    app_service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    prepare_stream: impl Fn(ClientConnection) -> F + Sync,
) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: Future<Output = std::io::Result<S>> + Send + 'static,
{
    let metrics = app_service_provider.get_service::<ApplicationMetricService>().await.unwrap();
    let routing_service = app_service_provider.get_service::<RoutingService>().await;
    let hypercfg = {
        let configuration_service = app_service_provider.get_service::<ConfigurationService>().await;
        configuration_service.get::<crate::configuration::HyperConfig>()
    };
    #[cfg(panic = "unwind")]
    super::super::handle_error::HandleError::install_request_panic_hook();
    futures::future::try_join_all(listeners.into_iter().map(|listener| {
        let metrics = metrics.clone();
        let prepare_stream = &prepare_stream;
        let app_service_provider = app_service_provider.clone();
        let middleware_pipeline = middleware_pipeline.clone();
        let routing_service = routing_service.clone();
        let hypercfg = hypercfg.clone();
        async move {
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
                        let hypercfg = hypercfg.capture().unwrap_or_default();
                        let Some(guard) = metrics.try_connection(hypercfg.max_socket_connections) else {
                            continue;
                        };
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
                        let stream = prepare_stream(ClientConnection { stream, _guard: guard });
                        let metrics = metrics.clone();
                        connections.spawn(async move {
                            let idle_timeout = Duration::from_secs(hypercfg.max_http_requests_per_socket_idle_timeout);
                            let prepared = if idle_timeout.is_zero() {
                                stream.await
                            } else {
                                let Ok(prepared) = tokio::time::timeout(idle_timeout, stream).await else {
                                    return;
                                };
                                prepared
                            };
                            let stream = match prepared {
                                Ok(stream) => stream,
                                Err(error) => {
                                    LOGGER::warn(format!("TLS handshake failed with {client_addr}: {error}"));
                                    return;
                                }
                            };
                            if let Err(e) = super::hyper_service::hyper_service(stream, client_addr, local_addr, app_service_provider, middleware_pipeline, routing_service, hypercfg, metrics).await {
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
