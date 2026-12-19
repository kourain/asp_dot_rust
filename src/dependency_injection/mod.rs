//! Use `#[inject]` for a custom constructor or derive `DependencyInjectableService`
//! to resolve dependencies directly into fields.
//!
//! ```
//! use asp_dot_rust::{
//!     configuration::Environment, macros::{DependencyInjectableService, inject},
//!     prelude::{CfgRequire, Serv},
//! };
//!
//! struct Settings { production: bool }
//!
//! #[inject]
//! impl Settings {
//!     fn new(mode: CfgRequire<Environment>) -> Self {
//!         Self { production: **mode == Environment::Production }
//!     }
//! }
//!
//! #[derive(DependencyInjectableService)]
//! struct Worker {
//!     settings: Serv<Settings>,
//!     #[di(default)]
//!     calls: usize,
//! }
//! ```

mod cycle_check;
mod edge;
mod inject_types;

pub use edge::{Dependency, DependencyEdge};
#[allow(deprecated)]
pub use inject_types::Cfg;
pub use inject_types::{CfgOption, CfgReload, CfgRequire, Serv, Servs};

/// Options for the built-in DI container. Both checks default to enabled in every environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceProviderOptions {
    /// Check scoped lifetimes in constructors and when resolving from the root.
    pub validate_scopes: bool,
    /// Check registered service dependencies during ApplicationBuilder::build().
    pub validate_on_build: bool,
}

impl Default for ServiceProviderOptions {
    fn default() -> Self {
        Self { validate_scopes: true, validate_on_build: true }
    }
}

#[async_trait::async_trait]
pub trait DependencyInjectableService: Send + Sync + 'static {
    fn dependencies() -> Dependency where Self: Sized;
    async fn inject(service_scope: &crate::services::service_provider::ServiceProviderScope) -> Self
    where
        Self: Sized;
    fn forgot_register_message() -> String
    where
        Self: Sized,
    {
        format!("Service {} not registered yet, did you forget?", std::any::type_name::<Self>())
    }
}

#[cfg(all(feature = "controller", not(all(target_arch = "wasm32", target_os = "unknown"))))]
#[async_trait::async_trait]
pub trait DependencyInjectableController: Send + Sync + 'static {
    fn dependencies() -> Dependency where Self: Sized { Dependency::default() }
    async fn inject(http_context: crate::http_context::HttpContext) -> Self
    where
        Self: Sized;
}

/// Creates a middleware from the services and the next middleware.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[async_trait::async_trait]
pub trait DependencyInjectableMiddleware {
    fn constructor_dependencies() -> Vec<DependencyEdge> where Self: Sized { Vec::new() }
    async fn inject(service_scope: &crate::services::service_provider::ServiceProviderScope, next: crate::middleware::MiddlewareNext) -> Self
    where
        Self: Sized;
}
