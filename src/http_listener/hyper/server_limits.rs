use crate::configuration::HyperConfig;
#[cfg(unix)]
use crate::logging::LOGGER;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Capacity shared by all HTTP and HTTPS listeners.
#[derive(Clone)]
pub(crate) struct ServerLimits {
    pub(super) socket_slots: Arc<Semaphore>,
    pub(super) request_slots: Arc<Semaphore>,
}

impl ServerLimits {
    pub(crate) fn new(config: &HyperConfig) -> Self {
        #[cfg(unix)]
        if let Ok((soft, _)) = rlimit::getrlimit(rlimit::Resource::NOFILE)
            && u64::try_from(config.max_socket_connections).unwrap_or(u64::MAX) > soft
        {
            LOGGER::warn(format!("max_socket_connections ({}) exceeds the open file limit ({soft})", config.max_socket_connections));
        }
        let slots = |limit: usize| Arc::new(Semaphore::new(limit.min(Semaphore::MAX_PERMITS)));
        Self {
            socket_slots: slots(config.max_socket_connections),
            request_slots: slots(config.max_concurrent_requests),
        }
    }
}
