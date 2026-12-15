use http::Response;
use http_body::{Body, Frame, SizeHint};
use hyper::body::Buf;
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio_util::sync::CancellationToken;

/// Keep the idle timer paused and the request slot taken until both middleware and response body finish.
pub(crate) struct RequestGuard {
    busy: watch::Sender<usize>,
    #[cfg_attr(not(feature = "websocket"), allow(dead_code))]
    slot: Mutex<Option<OwnedSemaphorePermit>>,
}

impl RequestGuard {
    pub(super) fn start(busy: &watch::Sender<usize>, slot: Option<OwnedSemaphorePermit>) -> Arc<Self> {
        busy.send_if_modified(|count| {
            *count += 1;
            *count == 1
        });
        Arc::new(Self { busy: busy.clone(), slot: Mutex::new(slot) })
    }

    pub(crate) async fn connection_closed(&self) {
        self.busy.closed().await;
    }

    pub(super) fn wrap_response<B>(self: Arc<Self>, response: Response<B>, disconnect: Option<CancellationToken>) -> Response<ResponseBody<B>> {
        let remaining = response.headers().get(http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok());
        response.map(|inner| ResponseBody { inner, _request: self, disconnect, remaining })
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

/// Lets an upgraded request give back its request slot while its connection stays busy.
#[cfg(feature = "websocket")]
#[derive(Clone)]
pub(crate) struct RequestSlot(std::sync::Weak<RequestGuard>);

#[cfg(feature = "websocket")]
impl RequestSlot {
    pub(super) fn new(request: &Arc<RequestGuard>) -> Self {
        Self(Arc::downgrade(request))
    }

    pub(crate) fn release(&self) {
        if let Some(request) = self.0.upgrade() {
            request.slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        }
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
        if self.remaining != Some(0) && let Some(token) = &self.disconnect {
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
