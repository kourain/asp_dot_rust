use super::activity::Activity;
use http::Response;
use http_body::{Body, Frame, SizeHint};
use hyper::body::Buf;
use std::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::{sync::CancellationToken, task::task_tracker::TaskTrackerToken};

use super::shutdown::Shutdown;

/// Keep an open connection busy until both middleware and the response body finish.
pub(crate) struct RequestGuard {
    activity: Arc<Activity>,
    #[cfg_attr(not(feature = "websocket"), allow(dead_code))]
    slot: Mutex<Option<OwnedSemaphorePermit>>,
    pub(super) disconnected: CancellationToken,
    disconnect_timeout: Duration,
    pub(super) request_aborted: CancellationToken,
    stopping: CancellationToken,
    /// The listener signalled `request_aborted`, and the pipeline can still send its response.
    signalled: AtomicBool,
    #[cfg(feature = "websocket")]
    upgraded: AtomicBool,
    /// The host waits for this request when it stops.
    _running: TaskTrackerToken,
}

impl RequestGuard {
    pub(super) fn start(activity: &Arc<Activity>, slot: Option<OwnedSemaphorePermit>, shutdown: &Shutdown, abort: &CancellationToken, disconnect_timeout: Duration) -> Arc<Self> {
        activity.begin_work();
        // Shutdown and ctx.abort() interrupt cleanup. A transport disconnect only
        // signals the public token, leaving the parent available for a hard stop.
        let disconnected = abort.child_token();
        Arc::new(Self {
            activity: activity.clone(),
            slot: Mutex::new(slot),
            request_aborted: disconnected.child_token(),
            disconnected,
            disconnect_timeout,
            stopping: shutdown.stopping.clone(),
            signalled: AtomicBool::new(false),
            #[cfg(feature = "websocket")]
            upgraded: AtomicBool::new(false),
            _running: shutdown.requests.token(),
        })
    }

    pub(crate) fn is_aborted(&self) -> bool {
        // After an action timeout the 408 has to be sent, and a stopping application lets its requests finish.
        self.disconnected.is_cancelled() || (self.request_aborted.is_cancelled() && !self.signalled.load(Ordering::Acquire))
    }

    fn signal(&self) {
        self.signalled.store(true, Ordering::Release);
        self.request_aborted.cancel();
    }

    pub(crate) async fn wait_for_abort(&self, abort: &CancellationToken) {
        let mut watch_connection = true;
        let mut watch_request = true;
        let mut watch_application = true;
        loop {
            tokio::select! {
                biased;
                () = abort.cancelled() => return,
                () = self.disconnected.cancelled() => break,
                () = self.activity.closed.cancelled(), if watch_connection => {
                    // Hyper also finishes its HTTP/1 connection when handing off a WebSocket.
                    if self.is_upgraded() {
                        watch_connection = false;
                        continue;
                    }
                    self.disconnected.cancel();
                    break;
                }
                () = self.request_aborted.cancelled(), if watch_request => {
                    if self.disconnected.is_cancelled() {
                        break;
                    }
                    if self.is_aborted() {
                        abort.cancel();
                        return;
                    }
                    watch_request = false;
                }
                () = self.stopping.cancelled(), if watch_application => {
                    self.signal();
                    watch_application = false;
                }
            }
        }
        // The pipeline keeps its request slot until it returns or this timer wins.
        if !self.disconnect_timeout.is_zero() {
            let _ = tokio::time::timeout(self.disconnect_timeout, abort.cancelled()).await;
        }
    }

    fn is_upgraded(&self) -> bool {
        #[cfg(feature = "websocket")]
        return self.upgraded.load(Ordering::Acquire);
        #[cfg(not(feature = "websocket"))]
        false
    }

    pub(super) fn wrap_response<B>(self: Arc<Self>, response: Response<B>, disconnect: Option<CancellationToken>) -> Response<ResponseBody<B>> {
        let remaining = response.headers().get(http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok());
        response.map(|inner| ResponseBody {
            inner,
            request: self,
            disconnect,
            remaining,
            waits_for_client: false,
        })
    }
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        self.activity.end_work();
    }
}

/// Actions and upgrades can update the request without keeping its slot alive.
#[derive(Clone)]
pub(crate) struct RequestLifetime(std::sync::Weak<RequestGuard>);

impl RequestLifetime {
    pub(super) fn new(request: &Arc<RequestGuard>) -> Self {
        Self(Arc::downgrade(request))
    }

    pub(crate) fn action_timed_out(&self) {
        if let Some(request) = self.0.upgrade() {
            request.signal();
        }
    }

    #[cfg(feature = "websocket")]
    pub(crate) fn upgrade(&self) {
        if let Some(request) = self.0.upgrade() {
            request.upgraded.store(true, Ordering::Release);
        }
    }

    #[cfg(feature = "websocket")]
    pub(crate) fn is_upgraded(&self) -> bool {
        self.0.upgrade().is_some_and(|request| request.is_upgraded())
    }

    #[cfg(feature = "websocket")]
    pub(crate) fn finish_upgrade(&self) -> std::io::Result<CancellationToken> {
        let request = self.0.upgrade().ok_or(std::io::ErrorKind::NotConnected)?;
        request.slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        Ok(request.disconnected.clone())
    }
}

/// Keep streaming responses exempt from the connection idle timeout, except while they wait for the client.
pub(super) struct ResponseBody<B> {
    inner: B,
    request: Arc<RequestGuard>,
    disconnect: Option<CancellationToken>,
    remaining: Option<u64>,
    /// Hyper has a frame and asks for the next one when the client has read enough.
    waits_for_client: bool,
}

impl<B> ResponseBody<B> {
    /// A frame that was ready when Hyper asked for it is no progress: the client was already the slower side.
    fn set_waits_for_client(&mut self, waits: bool) {
        match (std::mem::replace(&mut self.waits_for_client, waits), waits) {
            (false, true) => self.request.activity.end_work(),
            (true, false) => self.request.activity.begin_work(),
            _ => {}
        }
    }
}

impl<B> Drop for ResponseBody<B> {
    fn drop(&mut self) {
        self.set_waits_for_client(false);
        // Hyper may stop polling immediately after the last declared byte.
        if self.remaining != Some(0)
            && let Some(token) = &self.disconnect
        {
            token.cancel();
        }
    }
}

impl<B: Body + Unpin> Body for ResponseBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        let frame = Pin::new(&mut self.inner).poll_frame(cx);
        self.set_waits_for_client(matches!(&frame, Poll::Ready(Some(Ok(frame))) if frame.is_data()));
        let frame = std::task::ready!(frame);
        match &frame {
            None => self.disconnect = None,
            Some(Ok(frame)) => {
                if let (Some(remaining), Some(data)) = (&mut self.remaining, frame.data_ref()) {
                    *remaining = remaining.saturating_sub(data.remaining() as u64);
                }
            }
            Some(Err(_)) => {}
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}
