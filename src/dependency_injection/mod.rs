mod cycle_check;
mod edge;
mod inject_types;

pub use edge::{Dependency, DependencyEdge};
#[allow(deprecated)]
pub use inject_types::Cfg;
pub use inject_types::{CfgOption, CfgReload, CfgRequire, Serv, Servs};

#[async_trait::async_trait]
pub trait DependencyInjectableService: Send + Sync + 'static {
    fn dependencies() -> Dependency where Self: Sized;
    async fn inject(service_scope: &crate::services::service_provider::service_provider_scope::ServiceProviderScope) -> Self
    where
        Self: Sized;
    fn forgot_register_message() -> String
    where
        Self: Sized,
    {
        format!("Service {} not registered yet, did you forget?", std::any::type_name::<Self>())
    }
}

#[async_trait::async_trait]
pub trait DependencyInjectableController: Send + Sync + 'static {
    fn dependencies() -> Dependency where Self: Sized { Dependency::default() }
    async fn inject(http_context: crate::http_context::HttpContextRef) -> Self
    where
        Self: Sized;
}

/// Creates a middleware from the services and the next middleware.
#[async_trait::async_trait]
pub trait DependencyInjectableMiddleware {
    fn constructor_dependencies() -> Vec<DependencyEdge> where Self: Sized { Vec::new() }
    async fn inject(service_scope: &crate::services::service_provider::service_provider_scope::ServiceProviderScope, next: crate::middleware::MiddlewareNext) -> Self
    where
        Self: Sized;
}
