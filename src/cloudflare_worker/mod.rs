//! Cloudflare Workers support: routing, middleware, controllers and the core dependency injection,
//! with configuration read from the Worker `Env`.

mod application;
mod configuration;
mod controller;
mod from_services;
pub mod logging;
mod middleware;
mod routing;

pub use crate::{
    dependency_injection::{CfgOption, CfgReload, CfgRequire, Serv, ServiceProviderOptions, Servs},
    services::{
        configuration::{ConfigurationService, ConfigurationServiceBuilder},
        service_provider::{ServiceProviderScope, ServiceType},
    },
};
pub use application::{Application, ApplicationBuilder};
pub use controller::Controller;
pub use from_services::FromServices;
pub use middleware::Next;
pub use routing::RouteContext;
