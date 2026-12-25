use std::{
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    time::Duration,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// The state that the socket, the requests and the idle timer of a connection share.
pub(crate) struct Activity {
    opened: Instant,
    /// Milliseconds from `opened` to the last progress.
    last_progress: AtomicU64,
    /// Requests that wait for the application. A request that waits until its client reads does not count.
    busy: AtomicUsize,
    /// The last HTTP/1.x request has a body, which the application may not have read to its end.
    has_upload: AtomicBool,
    /// Cancelled when Hyper is done with the connection.
    pub(super) closed: CancellationToken,
}

impl Activity {
    pub(super) fn new() -> Self {
        Self {
            opened: Instant::now(),
            last_progress: AtomicU64::new(0),
            busy: AtomicUsize::new(0),
            has_upload: AtomicBool::new(false),
            closed: CancellationToken::new(),
        }
    }

    pub(super) fn set_has_upload(&self, has_upload: bool) {
        self.has_upload.store(has_upload, Ordering::Release);
    }

    pub(super) fn has_upload(&self) -> bool {
        self.has_upload.load(Ordering::Acquire)
    }

    pub(super) fn begin_work(&self) {
        self.busy.fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn end_work(&self) {
        self.record_progress();
        self.busy.fetch_sub(1, Ordering::AcqRel);
    }

    pub(super) fn record_progress(&self) {
        self.last_progress.store(self.opened.elapsed().as_millis() as u64, Ordering::Release);
    }

    /// Waits until the connection had no busy request and no progress for `duration`.
    pub(super) async fn idle_for(&self, duration: Duration) {
        loop {
            // Read `busy` first: a request records its progress before it stops being busy.
            let idle = match self.busy.load(Ordering::Acquire) {
                0 => self.opened.elapsed().saturating_sub(Duration::from_millis(self.last_progress.load(Ordering::Acquire))),
                _ => Duration::ZERO,
            };
            if idle >= duration {
                return;
            }
            tokio::time::sleep(duration - idle).await;
        }
    }
}
