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
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio_util::sync::CancellationToken;

/// Keep an open connection busy until both middleware and the response body finish.
pub(crate) struct RequestGuard {
    busy: watch::Sender<usize>,
    #[cfg_attr(not(feature = "websocket"), allow(dead_code))]
    slot: Mutex<Option<OwnedSemaphorePermit>>,
    pub(super) disconnected: CancellationToken,
    disconnect_timeout: Duration,
    pub(super) request_aborted: CancellationToken,
    action_timed_out: AtomicBool,
    #[cfg(feature = "websocket")]
    upgraded: AtomicBool,
}

impl RequestGuard {
    pub(super) fn start(busy: &watch::Sender<usize>, slot: Option<OwnedSemaphorePermit>, abort: &CancellationToken, disconnect_timeout: Duration) -> Arc<Self> {
        busy.send_if_modified(|count| {
            *count += 1;
            *count == 1
        });
        // Shutdown and ctx.abort() interrupt cleanup. A transport disconnect only
        // signals the public token, leaving the parent available for a hard stop.
        let disconnected = abort.child_token();
        Arc::new(Self {
            busy: busy.clone(),
            slot: Mutex::new(slot),
            request_aborted: disconnected.child_token(),
            disconnected,
            disconnect_timeout,
            action_timed_out: AtomicBool::new(false),
            #[cfg(feature = "websocket")]
            upgraded: AtomicBool::new(false),
        })
    }

    pub(crate) fn is_aborted(&self) -> bool {
        // A timed-out action signals its token but still needs to send the 408.
        self.disconnected.is_cancelled() || (self.request_aborted.is_cancelled() && !self.action_timed_out.load(Ordering::Acquire))
    }

    pub(crate) async fn wait_for_abort(&self, abort: &CancellationToken) {
        let mut watch_connection = true;
        let mut watch_request = true;
        loop {
            tokio::select! {
                biased;
                () = abort.cancelled() => return,
                () = self.disconnected.cancelled() => break,
                () = self.busy.closed(), if watch_connection => {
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
            _request: self,
            disconnect,
            remaining,
        })
    }
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        self.busy.send_if_modified(|count| {
            *count -= 1;
            *count == 0
        });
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
            request.action_timed_out.store(true, Ordering::Release);
            request.request_aborted.cancel();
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

/// Keep streaming responses exempt from the connection idle timeout.
pub(super) struct ResponseBody<B> {
    inner: B,
    _request: Arc<RequestGuard>,
    disconnect: Option<CancellationToken>,
    remaining: Option<u64>,
}

impl<B> Drop for ResponseBody<B> {
    fn drop(&mut self) {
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
        let frame = std::task::ready!(Pin::new(&mut self.inner).poll_frame(cx));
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

pub(super) async fn wait_for_idle(busy: &mut watch::Receiver<usize>, duration: Duration) {
    while busy.wait_for(|count| *count == 0).await.is_ok() {
        if tokio::time::timeout(duration, busy.changed()).await.is_err() {
            return;
        }
    }
}
