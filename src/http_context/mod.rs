mod http_header;
mod http_request;
mod http_response;

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex, OwnedMutexGuard};
pub use tokio_util::sync::CancellationToken;

#[cfg(feature = "websocket")]
pub use crate::middleware::web_sockets::{WEB_SOCKET_MANAGER_CONTEXT_KEY, WebSocket, WebSocketAcceptContext, WebSocketCloseFrame, WebSocketManager, WebSocketManagerRef, WebSocketMessage};
pub use http_header::HttpHeaderExt;
pub(crate) use http_header::append_vary;
#[cfg(feature = "controller")]
pub(crate) use http_header::{BodyFormat, content_type_media};
pub use http_request::HttpRequest;
pub(crate) use http_request::resolve_dot_segments;
pub use http_response::HttpResponse;
pub(crate) use http_response::ResponseHead;

/// Compatibility alias for controller constructors.
#[deprecated(note = "Use HttpContext instead")]
pub type HttpContextRef = HttpContext;

use crate::services::service_provider::ServiceProviderScope;
use crate::utils::ReadOnlyInternal;
use std::any::Any;
use std::collections::HashMap;

/// Key used by authorize middleware to store the authenticated user in `context_data`.
pub const USER_CONTEXT_KEY: &str = "user";

/// Request state exposed through [HttpContext].
pub struct HttpContextValue {
    pub request: HttpRequest,
    pub response: HttpResponse,
    /// ASP.NET Core's RequestAborted. Clone this token to observe a disconnect or abort.
    /// It is also cancelled when the application begins to stop. The request can still finish then.
    /// Middleware can replace it for downstream code without changing the transport's lifetime.
    pub request_aborted: CancellationToken,
    pub(crate) action_timeout: std::time::Duration,
    pub service_provider: ReadOnlyInternal<ServiceProviderScope>,
    /// Per-request bag for middleware and handlers (e.g. authenticated user under `"user"`).
    pub(crate) context_data: HashMap<String, Box<dyn Any + Send + Sync>>,
}

type Access = OwnedMutexGuard<HttpContextValue>;
type GuardSlot = Arc<OnceLock<Access>>;

/// The active handle owns exclusive access to the request. Cloning creates
/// an inactive handle. Call [Self::try_acquire] on it before use. Reading
/// or writing through an inactive handle panics.
pub struct HttpContext {
    inner: Arc<Mutex<HttpContextValue>>,
    access: GuardSlot,
    #[cfg(feature = "controller")]
    return_to: Option<GuardSlot>,
}

impl Clone for HttpContext {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            access: Arc::default(),
            #[cfg(feature = "controller")]
            return_to: None,
        }
    }
}

impl Deref for HttpContext {
    type Target = HttpContextValue;

    fn deref(&self) -> &Self::Target {
        self.access.get().expect("HttpContext access is held by another handle")
    }
}

impl DerefMut for HttpContext {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.slot_mut().get_mut().expect("HttpContext access is held by another handle")
    }
}

#[cfg(feature = "controller")]
impl Drop for HttpContext {
    fn drop(&mut self) {
        // Never unlock between controller and middleware. A cloned handle
        // must not be able to win a race with a timeout or panic handler.
        if let Some(parent) = self.return_to.take()
            && let Some(guard) = self.slot_mut().take()
        {
            let _ = parent.set(guard);
        }
    }
}

impl HttpContext {
    fn slot_mut(&mut self) -> &mut OnceLock<Access> {
        Arc::get_mut(&mut self.access).expect("HttpContext is still held by a controller")
    }

    /// Nonblocking. Only the active handle can read or write request state.
    pub fn try_acquire(&mut self) -> bool {
        if self.access.get().is_some() {
            return true;
        }
        let Ok(guard) = self.inner.clone().try_lock_owned() else {
            return false;
        };
        self.access.set(guard).is_ok()
    }

    /// Moves the existing guard to the controller until its context drops.
    #[cfg(feature = "controller")]
    pub(crate) fn transfer_to_controller(&mut self) -> Self {
        assert!(self.return_to.is_none(), "HttpContext is already owned by a controller");
        let guard = self.slot_mut().take().expect("HttpContext requires exclusive access");
        Self {
            inner: self.inner.clone(),
            access: Arc::new(OnceLock::from(guard)),
            return_to: Some(self.access.clone()),
        }
    }

    /// Returns the matched endpoint, or `None` when the path or method did not match.
    pub fn get_endpoint(&self) -> Option<&crate::services::routing::Endpoint> {
        self.request.get_endpoint()
    }

    pub(crate) fn new(request: HttpRequest, response: HttpResponse, service_provider: ServiceProviderScope, request_aborted: CancellationToken, action_timeout: std::time::Duration) -> Self {
        let inner = Arc::new(Mutex::new(HttpContextValue {
            request_aborted,
            action_timeout,
            request,
            response,
            service_provider: ReadOnlyInternal::new(service_provider),
            context_data: HashMap::new(),
        }));
        let guard = inner.clone().try_lock_owned().expect("new request mutex is unlocked");
        Self {
            inner,
            access: Arc::new(OnceLock::from(guard)),
            #[cfg(feature = "controller")]
            return_to: None,
        }
    }

    /// Signals the original request token and aborts the request, even before the first write.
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
