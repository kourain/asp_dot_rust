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

/// A service that runs beside the web host.
#[async_trait::async_trait]
pub trait BackGroundService: DependencyInjectableService + Send + Sync {
    /// Runs the service, like `BackgroundService.ExecuteAsync` in ASP.NET Core. `stopping` is cancelled when the
    /// application stops, after the last request. The service then has to finish its work and return. One that goes on
    /// holds up the shutdown until `HostBuilder.shutdown_timeout` is over and is dropped.
    async fn invoke_async(&mut self, stopping: CancellationToken);
}
