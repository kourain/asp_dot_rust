use async_trait::async_trait;
use std::sync::atomic::AtomicU64;

use crate::{
    dependency_injection::{DependencyInjectableService, Serv}, hosted_service::BackGroundService, logging::LOGGER, services::{memory_cache::MemoryCacheService, service_provider::service_provider_scope::ServiceProviderScope},
};
#[derive(Default)]
pub struct MemoryCacheCleanerBackgroundService {
    memcache: Serv<MemoryCacheService>,
    release_after_seconds: AtomicU64,
}
#[async_trait]
impl BackGroundService for MemoryCacheCleanerBackgroundService {
    async fn invoke_async(&mut self) {
        loop {
            LOGGER::verbose("run memory cache release");
            self.memcache.release_expired_cache();
            tokio::time::sleep(std::time::Duration::from_secs(self.release_after_seconds.load(std::sync::atomic::Ordering::Relaxed))).await;
        }
    }
}
#[async_trait::async_trait]
impl DependencyInjectableService for MemoryCacheCleanerBackgroundService {
    fn dependencies() -> crate::dependency_injection::Dependency {
        use crate::dependency_injection::{Dependency, DependencyEdge};
        Dependency { constructor: vec![DependencyEdge::service::<MemoryCacheService>()], ..Default::default() }
    }
    async fn inject(service_scope: &ServiceProviderScope) -> Self {
        let memcache = service_scope.get_service::<MemoryCacheService>().await;
        MemoryCacheCleanerBackgroundService {
            memcache,
            release_after_seconds: AtomicU64::new(60),
        }
    }
}
