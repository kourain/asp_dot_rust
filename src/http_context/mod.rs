mod http_header;
mod http_request;
mod http_response;

use std::ops::{Deref, DerefMut};

#[cfg(feature = "websocket")]
pub use crate::middleware::web_sockets::{WEB_SOCKET_MANAGER_CONTEXT_KEY, WebSocket, WebSocketAcceptContext, WebSocketCloseFrame, WebSocketManager, WebSocketManagerRef, WebSocketMessage};
pub use http_header::HttpHeaderExt;
pub(crate) use http_header::append_vary;
#[cfg(feature = "controller")]
pub(crate) use http_header::content_type_media;
pub use http_request::HttpRequest;
pub use http_response::HttpResponse;
pub(crate) use http_response::ResponseHead;

/// Compatibility alias for controller constructors.
#[deprecated(note = "Use HttpContext instead")]
pub type HttpContextRef = HttpContext;

use crate::services::service_provider::ServiceProviderScope;
use crate::utils::{ReadOnlyInternal, UnsafeArcMut};
use std::any::Any;
use std::collections::HashMap;

/// Key used by authorize middleware to store the authenticated user in `context_data`.
pub const USER_CONTEXT_KEY: &str = "user";

/// Request state exposed through [HttpContext].
pub struct HttpContextValue {
    pub request: HttpRequest,
    pub response: HttpResponse,
    pub service_provider: ReadOnlyInternal<ServiceProviderScope>,
    /// Per-request bag for middleware and handlers (e.g. authenticated user under `"user"`).
    pub(crate) context_data: HashMap<String, Box<dyn Any + Send + Sync>>,
}

/// A handle to the context for a single HTTP request.
///
/// Clones share the same [`HttpContextValue`]. While a mutable reference
/// to the context is live, do not access it through another handle.
/// Prefer passing `&HttpContext` or `&mut HttpContext` to helpers.
pub struct HttpContext(UnsafeArcMut<HttpContextValue>);

impl Clone for HttpContext {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl Deref for HttpContext {
    type Target = HttpContextValue;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for HttpContext {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl HttpContext {
    /// Returns the matched endpoint, or `None` when the path or method did not match.
    pub fn get_endpoint(&self) -> Option<&crate::services::routing::Endpoint> {
        self.request.get_endpoint()
    }

    pub(crate) fn new(request: HttpRequest, response: HttpResponse, service_provider: ServiceProviderScope) -> Self {
        Self(UnsafeArcMut::new(HttpContextValue {
            request,
            response,
            service_provider: ReadOnlyInternal::new(service_provider),
            context_data: HashMap::new(),
        }))
    }

    /// Breaks the response stream when the response has started,
    /// Does nothing when the response has not started, set the status and body instead.
    pub fn abort(&mut self) {
        #[cfg(feature = "websocket")]
        if let Some(manager) = self.get_item_mut::<WebSocketManager>(WEB_SOCKET_MANAGER_CONTEXT_KEY) {
            manager.abort_socket();
        }
        self.response.abort();
    }

    /// Stores a value in `context_data` under `key`.
    pub fn set_item<T: Any + Send + Sync + 'static>(&mut self, key: impl Into<String>, value: T) {
        self.context_data.insert(key.into(), Box::new(value));
    }

    /// Returns a reference to a value previously stored with `set_item`.
    pub fn get_item<T: Any + Send + Sync + 'static>(&self, key: &str) -> Option<&T> {
        self.context_data.get(key).and_then(|v| v.downcast_ref::<T>())
    }

    /// Returns a mutable reference to a value previously stored with `set_item`.
    pub fn get_item_mut<T: Any + Send + Sync + 'static>(&mut self, key: &str) -> Option<&mut T> {
        self.context_data.get_mut(key).and_then(|v| v.downcast_mut::<T>())
    }

    /// Removes and returns a value previously stored with `set_item`.
    pub fn take_item<T: Any + Send + Sync + 'static>(&mut self, key: &str) -> Option<T> {
        self.context_data.remove(key).and_then(|v| v.downcast::<T>().ok().map(|b| *b))
    }
}
