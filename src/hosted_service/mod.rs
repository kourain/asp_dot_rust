mod application_hosted_service;
mod application_lifetime;
mod configuration_watcher_backgroundservice;
mod memory_cache_cleaner_backgroundservice;
mod stop_signal;
mod web_application_host_service;

use crate::dependency_injection::DependencyInjectableService;
pub use application_hosted_service::ApplicationHostedService;
pub use application_lifetime::ApplicationLifetime;
pub use configuration_watcher_backgroundservice::ConfigurationWatcherBackgroundService;
pub use memory_cache_cleaner_backgroundservice::MemoryCacheCleanerBackgroundService;
pub use tokio_util::sync::CancellationToken;
pub(crate) use web_application_host_service::WebApplicationHostService;

/// A service that runs beside the web host. Implement one of the two methods.
#[async_trait::async_trait]
pub trait BackGroundService: DependencyInjectableService + Send + Sync {
    /// Runs the service. When the application stops, the service is dropped at its next `.await`.
    async fn invoke_async(&mut self) {
        panic!("{} must implement invoke_async or invoke_with_token_async", std::any::type_name::<Self>());
    }

    /// Runs the service with a token that is cancelled when the application stops, after the last request.
    /// The service then has the rest of `HostBuilder.shutdown_timeout` to finish its work and return.
    async fn invoke_with_token_async(&mut self, stopping: CancellationToken) {
        tokio::select! {
            () = self.invoke_async() => {}
            () = stopping.cancelled() => {}
        }
    }
}
