mod application_hosted_service;
mod configuration_watcher_backgroundservice;
mod memory_cache_cleaner_backgroundservice;
mod web_application_host_service;

use crate::dependency_injection::DependencyInjectableService;
pub use application_hosted_service::ApplicationHostedService;
pub use configuration_watcher_backgroundservice::ConfigurationWatcherBackgroundService;
pub use memory_cache_cleaner_backgroundservice::MemoryCacheCleanerBackgroundService;
pub(crate) use web_application_host_service::WebApplicationHostService;

#[async_trait::async_trait]
pub trait BackGroundService: DependencyInjectableService + Send + Sync {
    async fn invoke_async(&mut self);
}
