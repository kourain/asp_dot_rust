mod socket;

use crate::http_context::{HttpContext, HttpRequest, HttpResponse};
use crate::http_listener::hyper::RequestSlot;
use crate::services::configuration::ConfigurationService;
use crate::{Application, AspResult, configuration::WebSocketOptions, dependency_injection::CfgRequire, middleware::MiddlewareNext};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{HeaderMap, HeaderValue, Method, StatusCode, Version, header};
use hyper::upgrade::OnUpgrade;
use socket::KeepAlive;
use std::{io, sync::Arc, time::Duration};
use tokio::task::AbortHandle;
use tokio_tungstenite::tungstenite::{handshake::derive_accept_key, protocol::WebSocketConfig};

pub use socket::WebSocket;
pub use tokio_tungstenite::tungstenite::{Message as WebSocketMessage, protocol::CloseFrame as WebSocketCloseFrame};

pub struct WebSocketMiddleware {
    next: MiddlewareNext,
    options: CfgRequire<WebSocketOptions>,
}

fn origin_allowed(headers: &HeaderMap, allowed: &[String]) -> bool {
    if allowed.is_empty() || allowed.iter().any(|origin| origin == "*") {
        return true;
    }
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins.next() else { return true };
    origins.next().is_none() && origin.to_str().is_ok_and(|value| allowed.iter().any(|origin| origin.eq_ignore_ascii_case(value)))
}

#[async_trait::async_trait]
impl crate::dependency_injection::DependencyInjectableMiddleware for WebSocketMiddleware {
    async fn inject(_service_scope: &crate::services::service_provider::ServiceProviderScope, next: MiddlewareNext) -> Self {
        let configuration_service = _service_scope.get_service::<ConfigurationService>().await;
        let options = if configuration_service.contains::<WebSocketOptions>() {
            configuration_service.get::<WebSocketOptions>().capture().unwrap_or_default()
        } else {
            CfgRequire(Arc::new(WebSocketOptions::default()))
        };
        Self { next, options }
    }
}

#[async_trait::async_trait]
impl crate::middleware::Middleware for WebSocketMiddleware {
    async fn inject_invoke_async(&self, ctx: &mut HttpContext) -> AspResult {
        if ctx.get_item::<WebSocketManager>(WEB_SOCKET_MANAGER_CONTEXT_KEY).is_none()
            && let Some(manager) = WebSocketManager::from_request(&mut ctx.request, &self.options)
        {
            if !origin_allowed(&ctx.request.headers, &self.options.allowed_origins) {
                ctx.response.status_code = StatusCode::FORBIDDEN;
                return Ok(());
            }
            ctx.set_item(WEB_SOCKET_MANAGER_CONTEXT_KEY, manager);
        }
        self.next.next_async(ctx).await
    }
}

impl Application {
    pub fn use_web_sockets_with_options(&mut self, options: WebSocketOptions) -> &mut Self {
        let options = Arc::new(options);
        self.use_factory(move |next| WebSocketMiddleware { next, options: CfgRequire(options.clone()) })
    }

    pub fn use_web_sockets(&mut self) -> &mut Self {
        self.use_middleware::<WebSocketMiddleware>()
    }
}

/// The protocol switch that is not committed yet.
struct PendingUpgrade {
    on_upgrade: OnUpgrade,
    // HTTP/2 extended CONNECT does not use Sec-WebSocket-Accept.
    accept_key: Option<HeaderValue>,
    request_slot: Option<RequestSlot>,
}

pub const WEB_SOCKET_MANAGER_CONTEXT_KEY: &str = "web_socket_manager";

/// Owns the upgrade and active socket for this request.
pub struct WebSocketManager {
    pending: Option<PendingUpgrade>,
    options: Arc<WebSocketOptions>,
    active_socket: Option<AbortHandle>,
}

fn tokens(headers: &HeaderMap, name: header::HeaderName) -> impl Iterator<Item = &str> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

impl WebSocketManager {
    fn from_request(req: &mut HttpRequest, options: &Arc<WebSocketOptions>) -> Option<Self> {
        let headers = &req.headers;
        if !tokens(headers, header::SEC_WEBSOCKET_VERSION).any(|version| version == "13") {
            return None;
        }
        let accept_key = match req.http_version {
            Version::HTTP_11 if req.method == Method::GET => {
                if !tokens(headers, header::CONNECTION).any(|token| token.eq_ignore_ascii_case("upgrade")) || !tokens(headers, header::UPGRADE).any(|token| token.eq_ignore_ascii_case("websocket")) {
                    return None;
                }
                let mut keys = headers.get_all(header::SEC_WEBSOCKET_KEY).iter();
                let key = keys.next()?.as_bytes();
                if keys.next().is_some() || key.len() != 24 || STANDARD.decode(key).ok()?.len() != 16 {
                    return None;
                }
                Some(HeaderValue::from_str(&derive_accept_key(key)).ok()?)
            }
            Version::HTTP_2 if req.method == Method::CONNECT && req.extensions.get::<hyper::ext::Protocol>()?.as_str() == "websocket" => None,
            _ => return None,
        };
        let on_upgrade = req.extensions.remove::<OnUpgrade>()?;
        Some(Self {
            pending: Some(PendingUpgrade { on_upgrade, accept_key, request_slot: req.extensions.get::<RequestSlot>().cloned() }),
            options: options.clone(),
            active_socket: None,
        })
    }

    pub(crate) fn abort_socket(&mut self) {
        if let Some(socket) = self.active_socket.take() {
            socket.abort();
        }
    }
}

impl Drop for WebSocketManager {
    fn drop(&mut self) {
        self.abort_socket();
    }
}

/// Settings for an individual connection. Unset values inherit the middleware options.
#[derive(Debug, Default)]
pub struct WebSocketAcceptContext<'a> {
    pub sub_protocol: Option<&'a str>,
    pub keep_alive_interval: Option<Duration>,
    /// Zero disables the Pong deadline for this connection.
    pub keep_alive_timeout: Option<Duration>,
}

/// The current request's WebSocket feature, analogous to HttpContext.WebSockets.
pub struct WebSocketManagerRef<'a> {
    manager: Option<&'a mut WebSocketManager>,
    headers: &'a HeaderMap,
    response: &'a mut HttpResponse,
}

impl HttpContext {
    pub fn web_sockets(&mut self) -> WebSocketManagerRef<'_> {
        let context: &mut crate::http_context::HttpContextValue = self;
        WebSocketManagerRef {
            manager: context.context_data.get_mut(WEB_SOCKET_MANAGER_CONTEXT_KEY).and_then(|item| item.downcast_mut()),
            headers: &context.request.headers,
            response: &mut context.response,
        }
    }
}

impl WebSocketManagerRef<'_> {
    pub fn is_web_socket_request(&self) -> bool {
        self.manager.is_some()
    }

    pub fn requested_protocols(&self) -> impl Iterator<Item = &str> {
        tokens(self.headers, header::SEC_WEBSOCKET_PROTOCOL)
    }

    pub async fn accept_web_socket_async(&mut self) -> io::Result<WebSocket> {
        self.accept_web_socket_with_context_async(WebSocketAcceptContext::default()).await
    }

    pub async fn accept_web_socket_with_context_async(&mut self, context: WebSocketAcceptContext<'_>) -> io::Result<WebSocket> {
        if self.response.has_started() {
            return Err(io::Error::other("HTTP response already started"));
        }
        let protocol = self.select_protocol(context.sub_protocol)?;
        let manager = self.manager.as_deref_mut().ok_or_else(|| io::Error::other("WebSocket upgrade unavailable"))?;
        manager.accept(self.response, protocol, context).await
    }

    /// Validates the subprotocol chosen by the application against the client's offers.
    fn select_protocol(&self, selected: Option<&str>) -> io::Result<Option<HeaderValue>> {
        let Some(protocol) = selected else { return Ok(None) };
        // A subprotocol uses the HTTP token grammar and is case-sensitive.
        if header::HeaderName::from_bytes(protocol.as_bytes()).is_err() || !self.requested_protocols().any(|offered| offered == protocol) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid or unoffered WebSocket subprotocol"));
        }
        HeaderValue::from_str(protocol).map(Some).map_err(io::Error::other)
    }
}

impl WebSocketManager {
    async fn accept(&mut self, response: &mut HttpResponse, protocol: Option<HeaderValue>, context: WebSocketAcceptContext<'_>) -> io::Result<WebSocket> {
        let Self { options, pending, active_socket } = self;
        let keep_alive = KeepAlive {
            interval: context.keep_alive_interval.unwrap_or(options.keep_alive_interval),
            timeout: context.keep_alive_timeout.or(options.keep_alive_timeout).filter(|timeout| !timeout.is_zero()),
        };
        let config = WebSocketConfig::default().max_message_size(options.max_message_size).max_frame_size(options.max_frame_size);
        let PendingUpgrade { on_upgrade, accept_key, request_slot } = pending.take().ok_or_else(|| io::Error::other("WebSocket upgrade already consumed"))?;
        Self::commit_handshake(response, protocol, accept_key)?;
        let transport = on_upgrade.await.map_err(|error| {
            response.abort_token.cancel();
            io::Error::other(error)
        })?;
        // An upgraded socket is bounded by the socket and stream limits, not by the request limit.
        if let Some(slot) = request_slot {
            slot.release();
        }
        let (socket, abort_handle) = WebSocket::new(transport, keep_alive, config, options.close_timeout, response.abort_token.clone()).await;
        *active_socket = Some(abort_handle);
        Ok(socket)
    }

    /// Writes the handshake response: 101 with an accept key on HTTP/1.1, 200 on HTTP/2.
    fn commit_handshake(response: &mut HttpResponse, protocol: Option<HeaderValue>, accept_key: Option<HeaderValue>) -> io::Result<()> {
        response.headers.remove(header::SEC_WEBSOCKET_EXTENSIONS);
        response.headers.remove(header::SEC_WEBSOCKET_PROTOCOL);
        if let Some(protocol) = protocol {
            response.headers.insert(header::SEC_WEBSOCKET_PROTOCOL, protocol);
        }
        if let Some(key) = accept_key {
            response.status_code = StatusCode::SWITCHING_PROTOCOLS;
            response.headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
            response.headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
            response.headers.insert(header::SEC_WEBSOCKET_ACCEPT, key);
        } else {
            response.status_code = StatusCode::OK;
            response.headers.remove(header::CONNECTION);
            response.headers.remove(header::UPGRADE);
            response.headers.remove(header::SEC_WEBSOCKET_ACCEPT);
        }
        response.commit_upgrade()
    }
}
