use crate::{
    configuration::HyperConfig,
    dependency_injection::{CfgRequire, Serv},
    http_context::{HttpContext, HttpRequest, HttpResponse},
    logging::LOGGER,
    middleware::MiddlewareNext,
    services::{
        routing::{MAX_BODY_SIZE_ATTRIBUTE, ResolvedRoute, RoutingResult, RoutingService},
        service_provider::ServiceProviderScope,
    },
    utils::ReadLimits,
};
use hyper::{body::Body as _, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::conn::auto as auto_conn;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Semaphore;
use ulid::Ulid;

use super::super::handle_error::HandleError;
use super::{activity::Activity, http_context_wrapper::RequestGuard, shutdown::Shutdown};

/// Size of the headers: name + value + 4 bytes (`: ` and CRLF) for each of them.
fn headers_size(headers: &http::HeaderMap) -> usize {
    headers.iter().map(|(name, value)| name.as_str().len() + value.len() + 4).sum()
}

/// The body limit of the request: the limit of the route it resolves to, or `max_request_body_size` when the route has none.
fn max_body_size_of(route: &ResolvedRoute, limits: &HyperConfig) -> usize {
    match &route.route_info {
        RoutingResult::Found(info) => info.metadata.get::<usize>(MAX_BODY_SIZE_ATTRIBUTE).unwrap_or(limits.max_request_body_size),
        _ => limits.max_request_body_size,
    }
}

/// Tells if an HTTP/1.x request has exactly one valid `Host` header, as RFC 9112 requires. HTTP/1.0 can omit it.
fn has_valid_host<B>(req: &http::Request<B>) -> bool {
    if req.version() > http::Version::HTTP_11 {
        return true;
    }
    let mut hosts = req.headers().get_all(http::header::HOST).iter();
    match (hosts.next(), hosts.next()) {
        (None, _) => req.version() < http::Version::HTTP_11,
        // The value is empty when the target has no authority.
        (Some(host), None) => host.is_empty() || is_host_and_port(host.as_bytes()),
        (Some(_), Some(_)) => false,
    }
}

fn is_host_and_port(value: &[u8]) -> bool {
    let Ok(authority) = http::uri::Authority::try_from(value) else {
        return false;
    };
    let (text, host) = (authority.as_str(), authority.host());
    let is_port = |rest: &str| rest.is_empty() || rest.strip_prefix(':').is_some_and(|port| port.bytes().all(|digit| digit.is_ascii_digit()));
    // `strip_prefix` fails when the authority has user information.
    !host.is_empty() && text.strip_prefix(host).is_some_and(is_port)
}

/// The status to refuse the request with when it is over `max_request_headers_size` (431)
/// or its declared `Content-Length` is over `max_body_size` (413).
fn exceeds_limits<B>(req: &http::Request<B>, limits: &HyperConfig, max_body_size: usize) -> Option<http::StatusCode> {
    if headers_size(req.headers()) > limits.max_request_headers_size {
        return Some(http::StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
    }
    let declared_length = req
        .headers()
        .get(http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u128>().ok());
    if declared_length.is_some_and(|length| length > max_body_size as u128) {
        return Some(http::StatusCode::PAYLOAD_TOO_LARGE);
    }
    None
}

/// Serve a single accepted connection over HTTP/1 or HTTP/2 (negotiated
/// automatically). `io` can be a plain `TcpStream` (HTTP) or a TLS-wrapped
/// stream such as `tokio_rustls::server::TlsStream<TcpStream>` (HTTPS) —
/// both implement `AsyncRead + AsyncWrite`, so this function is shared by
/// the HTTP and HTTPS listeners instead of being duplicated.
///
/// The peer/local socket addresses are taken as parameters (rather than
/// queried from `io` itself) because a TLS stream no longer exposes
/// `peer_addr`/`local_addr` directly; callers grab these from the raw
/// `TcpStream` before wrapping it (e.g. before the TLS handshake).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn hyper_service<S>(
    io: S,
    client_socket_addr: SocketAddr,
    local_listen_socket_addr: SocketAddr,
    scheme: http::uri::Scheme,
    service_provider: Arc<ServiceProviderScope>,
    middleware_pipeline: MiddlewareNext,
    routing_service: Serv<RoutingService>,
    hypercfg: CfgRequire<HyperConfig>,
    request_slots: Arc<Semaphore>,
    shutdown: Shutdown,
    activity: Arc<Activity>,
) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let connection_id: Arc<Ulid> = Arc::new(Ulid::generate());
    let limits = hypercfg.clone();
    // A pipeline can still be running after Hyper has discarded its response body.
    let _closed = activity.closed.clone().drop_guard();
    // The TLS handshake has its own timeout.
    activity.record_progress();
    let requests = activity.clone();
    let stopping = shutdown.stopping.clone();
    let hyper_service = service_fn(move |req: http::Request<hyper::body::Incoming>| {
        let request_slots = request_slots.clone();
        let shutdown = shutdown.clone();
        let requests = requests.clone();
        let service_provider = service_provider.clone();
        let middleware_pipeline = middleware_pipeline.clone();
        let limits = limits.clone();
        let routing_service = routing_service.clone();
        let connection_id = connection_id.clone();
        let scheme = scheme.clone();
        async move {
            // Count the request only when it runs. Hyper can take it earlier, while the client still has
            // to read the previous response.
            // Never queue: a request over the server limit is refused at once.
            let slot = request_slots.try_acquire_owned().ok();
            let overloaded = slot.is_none();
            let abort = shutdown.abort.child_token();
            let request = RequestGuard::start(&requests, slot, &shutdown, &abort, Duration::from_secs(limits.disconnect_timeout));
            requests.set_has_upload(req.version() <= http::Version::HTTP_11 && !req.body().is_end_stream());
            let routing_info = routing_service.resolve(req.uri(), req.method());
            if overloaded {
                // Keep an HTTP/1.x connection reusable when there is no unread body.
                let close = req.version() <= http::Version::HTTP_11 && !req.body().is_end_stream();
                let response = HttpResponse::status_only(http::StatusCode::SERVICE_UNAVAILABLE, close);
                return Ok::<_, std::io::Error>(request.wrap_response(response, None));
            }
            let max_body_size = max_body_size_of(&routing_info, &limits);
            let refused = if has_valid_host(&req) { exceeds_limits(&req, &limits, max_body_size) } else { Some(http::StatusCode::BAD_REQUEST) };
            if let Some(status) = refused {
                LOGGER::warn(format!("{} {} {} refused with {}", client_socket_addr, req.method(), req.uri(), status));
                // the request body is not read, an HTTP/1.x connection can not be reused
                let response = HttpResponse::status_only(status, req.version() <= http::Version::HTTP_11);
                return Ok(request.wrap_response(response, None));
            }
            let mut custom_req = HttpRequest::from_http(req, routing_info, max_body_size, client_socket_addr, local_listen_socket_addr, connection_id);
            custom_req.scheme = scheme;
            custom_req.body.set_read_limits(ReadLimits {
                timeout: Duration::from_secs(limits.request_body_read_timeout),
                min_rate: limits.min_request_body_data_rate,
                grace_period: Duration::from_secs(limits.min_request_body_data_rate_grace_period),
            });

            // The response sends its head through `head_rx` as soon as the first byte is written or the response is complete
            let method = custom_req.method.clone();
            let disconnect = request.disconnected.clone().drop_guard();
            let (custom_resp, head_rx) = HttpResponse::new_streaming(&method, abort, super::RequestLifetime::new(&request));
            let http_context = HttpContext::new(
                custom_req,
                custom_resp,
                service_provider.create_scope(),
                request.request_aborted.clone(),
                Duration::from_secs(limits.action_timeout),
            );
            let response = HandleError::run(middleware_pipeline, http_context, head_rx, request.clone()).await?;
            let status = response.status();
            let has_body = method != http::Method::HEAD
                && !(method == http::Method::CONNECT && status.is_success())
                && !status.is_informational()
                && !matches!(status, http::StatusCode::NO_CONTENT | http::StatusCode::NOT_MODIFIED);
            Ok(request.wrap_response(response, has_body.then_some(disconnect.disarm())))
        }
    });
    let mut builder = auto_conn::Builder::new(hyper_util::rt::TokioExecutor::new());
    let header_timeout = Duration::from_secs(hypercfg.header_read_timeout);
    builder.http1().timer(TokioTimer::new()).header_read_timeout((!header_timeout.is_zero()).then_some(header_timeout));

    let mut http2 = builder.http2();
    http2
        .timer(TokioTimer::new())
        .max_concurrent_streams(hypercfg.max_http2_requests_per_socket)
        .max_header_list_size(u32::try_from(hypercfg.max_request_headers_size).unwrap_or(u32::MAX));
    // Hyper cannot disable the PING acknowledgement timeout separately.
    if hypercfg.http2_keep_alive_interval == 0 || hypercfg.http2_keep_alive_timeout == 0 {
        http2.keep_alive_interval(None);
    } else {
        http2
            .keep_alive_interval(Duration::from_secs(hypercfg.http2_keep_alive_interval))
            .keep_alive_timeout(Duration::from_secs(hypercfg.http2_keep_alive_timeout));
    }
    let io = TokioIo::new(io);
    #[cfg(feature = "websocket")]
    let connection = {
        // HTTP/2 negotiates extended CONNECT before requests reach middleware.
        builder.http2().enable_connect_protocol();
        builder.serve_connection_with_upgrades(io, hyper_service)
    };
    #[cfg(not(feature = "websocket"))]
    let connection = builder.serve_connection(io, hyper_service);
    let idle = Duration::from_secs(hypercfg.max_http_requests_per_socket_idle_timeout);
    let idle_for = async |duration: Duration| match duration.is_zero() {
        true => std::future::pending().await,
        false => activity.idle_for(duration).await,
    };
    tokio::pin!(connection);
    tokio::select! {
        biased;
        result = &mut connection => return result.map_err(std::io::Error::other),
        () = stopping.cancelled() => {}
        () = idle_for(idle) => {}
    }
    connection.as_mut().graceful_shutdown();
    // Responses in flight can finish while their clients read them.
    let idle = idle.saturating_mul(2);
    tokio::select! {
        biased;
        result = connection => result.map_err(std::io::Error::other),
        () = idle_for(idle) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("{client_socket_addr} read nothing for {} seconds, connection closed", idle.as_secs()),
        )),
    }
}
