use http::Response;
use http_body::{Body, Frame, SizeHint};
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::watch;

/// Keep the idle timer paused until both middleware and response body finish.
pub(crate) struct RequestGuard(watch::Sender<usize>);

impl RequestGuard {
    pub(super) fn start(busy: &watch::Sender<usize>) -> Arc<Self> {
        busy.send_if_modified(|count| {
            *count += 1;
            *count == 1
        });
        Arc::new(Self(busy.clone()))
    }

    pub(super) fn wrap_response<B>(self: Arc<Self>, response: Response<B>) -> Response<ResponseBody<B>> {
        response.map(|inner| ResponseBody { inner, _request: self })
    }
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        self.0.send_if_modified(|count| {
            *count -= 1;
            *count == 0
        });
    }
}

/// Keep streaming responses exempt from the connection idle timeout.
pub(super) struct ResponseBody<B> {
    inner: B,
    _request: Arc<RequestGuard>,
}

impl<B: Body + Unpin> Body for ResponseBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        Pin::new(&mut self.inner).poll_frame(cx)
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
