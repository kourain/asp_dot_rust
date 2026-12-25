use tokio_util::{sync::CancellationToken, task::TaskTracker};

/// How the connections of the listeners end.
#[derive(Clone)]
pub(crate) struct Shutdown {
    /// Take no more requests: connections close when they are idle or have sent their response.
    pub(super) stopping: CancellationToken,
    /// Interrupt the requests that are still running.
    pub(super) abort: CancellationToken,
    /// The running requests. A WebSocket outlives its Hyper connection.
    pub(super) requests: TaskTracker,
}
