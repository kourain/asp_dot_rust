use http_body::{Body, Frame, SizeHint};
use hyper::rt::Executor;
use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

#[derive(Clone)]
pub(super) struct ConnectionActivity(watch::Sender<Activity>);

struct Activity {
    active_requests: usize,
    idle_since: Instant,
}

impl ConnectionActivity {
    pub(super) fn new() -> Self {
        Self(watch::Sender::new(Activity {
            active_requests: 0,
            idle_since: Instant::now(),
        }))
    }

    pub(super) fn start_request(&self) -> ActiveRequest {
        self.0.send_if_modified(|activity| {
            activity.active_requests += 1;
            activity.active_requests == 1
        });
        ActiveRequest(self.0.clone())
    }

    pub(super) async fn wait_for_idle_timeout(&self, timeout: Duration) {
        let mut activity = self.0.subscribe();
        loop {
            let idle_since = {
                let state = activity.borrow_and_update();
                (state.active_requests == 0).then_some(state.idle_since)
            };
            if let Some(idle_since) = idle_since {
                tokio::select! {
                    biased;
                    _ = activity.changed() => {},
                    _ = tokio::time::sleep(timeout.saturating_sub(idle_since.elapsed())) => return,
                }
            } else {
                let _ = activity.changed().await;
            }
        }
    }
}

// Hyper executes HTTP/2 request streams and upgraded send streams here.
// Track both through completion, including streaming bodies and extended CONNECT.
impl<F: Future + Send + 'static> Executor<F> for ConnectionActivity
where
    F::Output: Send + 'static,
{
    fn execute(&self, future: F) {
        let request = self.start_request();
        tokio::spawn(async move {
            let _request = request;
            future.await;
        });
    }
}

pub(super) struct ActiveRequest(watch::Sender<Activity>);

impl Drop for ActiveRequest {
    fn drop(&mut self) {
        self.0.send_if_modified(|activity| {
            activity.active_requests -= 1;
            if activity.active_requests == 0 {
                activity.idle_since = Instant::now();
                return true;
            }
            false
        });
    }
}

// HTTP/1 runs in the connection task. Hold its guard from service dispatch
// until Hyper finishes with the response body.
pub(super) struct TrackedBody<B> {
    pub(super) inner: B,
    pub(super) _request: Option<ActiveRequest>,
}

impl<B: Body + Unpin> Body for TrackedBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}
