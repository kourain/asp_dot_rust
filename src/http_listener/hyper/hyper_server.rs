use super::{ServerLimits, connection::ClientSocket, shutdown::Shutdown};
use crate::{
    logging::LOGGER,
    middleware::MiddlewareNext,
    services::{configuration::ConfigurationService, routing::RoutingService, service_provider::ServiceProviderScope},
};
use std::{sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::task::{JoinError, JoinSet};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

/// Pause after a failed accept, so an exhausted resource does not spin the loop.
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// The client left or stayed silent, like a TCP health check of a proxy does.
fn is_disconnect(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, TimedOut, UnexpectedEof};
    matches!(kind, BrokenPipe | ConnectionAborted | ConnectionReset | TimedOut | UnexpectedEof)
}

pub(crate) async fn serve_listeners<S, F>(
    listeners: Vec<TcpListener>,
    scheme: http::uri::Scheme,
    app_service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    limits: &ServerLimits,
    stopping: CancellationToken,
    prepare_stream: impl Fn(ClientSocket) -> F + Sync,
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
    // Streaming pipelines and upgraded sockets can outlive Hyper's connection future.
    let shutdown = Shutdown {
        stopping,
        abort: CancellationToken::new(),
        requests: TaskTracker::new(),
    };
    let _abort_on_drop = shutdown.abort.clone().drop_guard();
    futures::future::try_join_all(listeners.into_iter().map(|listener| {
        let prepare_stream = &prepare_stream;
        let shutdown = &shutdown;
        let scheme = &scheme;
        let app_service_provider = app_service_provider.clone();
        let middleware_pipeline = middleware_pipeline.clone();
        let routing_service = routing_service.clone();
        let hypercfg = hypercfg.clone();
        async move {
            // Dropping the listener future aborts its connections, so a stopped host closes them.
            let mut connections = JoinSet::new();
            let report = |completed: Result<(), JoinError>| {
                if let Err(error) = completed {
                    LOGGER::error(format!("{scheme} connection task failed: {error}"));
                }
            };
            loop {
                let accepted = tokio::select! {
                    () = shutdown.stopping.cancelled() => break,
                    accepted = listener.accept() => accepted,
                    Some(completed) = connections.join_next() => {
                        report(completed);
                        continue;
                    }
                };
                match accepted {
                    Ok((stream, client_addr)) => {
                        let Ok(local_addr) = stream.local_addr() else {
                            LOGGER::warn("Failed to read local socket address, dropping connection");
                            continue;
                        };
                        let Some(stream) = ClientSocket::try_open(stream, &limits.socket_slots) else {
                            continue;
                        };
                        let hypercfg = hypercfg.capture().unwrap_or_default();
                        let app_service_provider = app_service_provider.clone();
                        let middleware_pipeline = middleware_pipeline.clone();
                        let routing_service = routing_service.clone();
                        let request_slots = limits.request_slots.clone();
                        let shutdown = shutdown.clone();
                        let scheme = scheme.clone();
                        let activity = stream.activity.clone();
                        let stream = prepare_stream(stream);
                        connections.spawn(async move {
                            let timeout = Duration::from_secs(hypercfg.max_http_requests_per_socket_idle_timeout);
                            let prepared = async {
                                if timeout.is_zero() {
                                    return stream.await;
                                }
                                tokio::time::timeout(timeout, stream).await.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
                            };
                            let prepared = tokio::select! {
                                biased;
                                prepared = prepared => prepared,
                                () = shutdown.stopping.cancelled() => return,
                            };
                            let stream = match prepared {
                                Ok(stream) => stream,
                                Err(error) => {
                                    let message = format!("TLS handshake failed with {client_addr}: {error}");
                                    if is_disconnect(error.kind()) {
                                        LOGGER::debug(message);
                                    } else {
                                        LOGGER::warn(message);
                                    }
                                    return;
                                }
                            };
                            if let Err(e) =
                                super::hyper_service::hyper_service(stream, client_addr, local_addr, scheme.clone(), app_service_provider, middleware_pipeline, routing_service, hypercfg, request_slots, shutdown, activity).await
                            {
                                // The client disconnected, broke the protocol or was too slow.
                                LOGGER::debug(format!("{scheme} connection from {client_addr} failed: {e}"));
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
                                tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
                            }
                        }
                        continue;
                    }
                }
            }
            drop(listener);
            while let Some(completed) = connections.join_next().await {
                report(completed);
            }
            Ok::<(), std::io::Error>(())
        }
    }))
    .await?;
    shutdown.requests.close();
    shutdown.requests.wait().await;
    Ok(())
}
