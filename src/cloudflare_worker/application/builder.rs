use super::Application;
use crate::cloudflare_worker::{
    ConfigurationService, ConfigurationServiceBuilder, Controller, FromServices, Next, RouteContext, ServiceProviderOptions, ServiceProviderScope, ServiceType,
    configuration::{EnvConfiguration, from_env},
    middleware::{self, Middleware},
    routing::{Handler, Router},
};
use serde::de::DeserializeOwned;
use std::{future::Future, rc::Rc, sync::Arc};
use worker::{Env, Method, Request, Response, Result};

/// Registers routes, middleware, services and configuration, then `build` validates them.
pub struct ApplicationBuilder {
    router: Router,
    middleware: Vec<Middleware>,
    validate_on_build: bool,
    env_configuration: Vec<EnvConfiguration>,
    pub services: ServiceProviderScope,
    /// Configuration set in code. Values bound to the Worker `Env` are added with `configure`.
    pub configuration: ConfigurationServiceBuilder,
}

impl Default for ApplicationBuilder {
    fn default() -> Self {
        Self {
            router: Router::default(),
            middleware: Vec::new(),
            validate_on_build: ServiceProviderOptions::default().validate_on_build,
            env_configuration: Vec::new(),
            services: ServiceProviderScope::default(),
            configuration: ConfigurationServiceBuilder::new(),
        }
    }
}

impl ApplicationBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Check registered service dependencies in `build`. Enabled by default.
    pub fn validate_on_build(&mut self, enabled: bool) -> &mut Self {
        self.validate_on_build = enabled;
        self
    }

    /// Check scoped lifetimes in constructors and when resolving from the root. Enabled by default.
    pub fn validate_scopes(&mut self, enabled: bool) -> &mut Self {
        self.services.validate_scopes(enabled);
        self
    }

    /// Maps `handler` to `path` for every method.
    pub fn map<F, Fut>(&mut self, path: &str, handler: F) -> &mut Self
    where
        F: Fn(Request, RouteContext) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.router.add(path, None, handler_of(handler));
        self
    }

    /// Maps `action` to `path` for one method.
    pub fn map_action<F, Fut>(&mut self, method: Method, path: &str, action: F) -> &mut Self
    where
        F: Fn(Request, RouteContext) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.router.add(path, Some(method), handler_of(action));
        self
    }

    pub fn add_controller<C: Controller>(&mut self) -> &mut Self {
        C::register(self);
        self
    }

    /// Resolve D from this request's scope immediately before invoking the middleware.
    pub fn inject_invoke<D, F, Fut>(&mut self, invoke: F) -> &mut Self
    where
        D: FromServices + 'static,
        F: Fn(Request, RouteContext, D, Next) -> Fut + 'static,
        Fut: Future<Output = Result<Response>> + 'static,
    {
        self.middleware.push(middleware::inject(invoke));
        self
    }

    /// Read the configuration of type T from the Worker `Env` binding `name`: a `[vars]` entry
    /// (text or JSON object) or a secret, deserialized into T. It is read once, in `build`.
    /// A missing binding leaves T registered without a value; one that does not fit T is logged and
    /// treated the same way. Either way a `CfgRequire<T>` dependency then fails the build check.
    pub fn configure<T>(&mut self, name: &'static str) -> &mut Self
    where
        T: DeserializeOwned + Send + Sync + 'static,
    {
        self.env_configuration.push(from_env::<T>(name));
        self
    }

    /// Reads the `configure` bindings from `env`, builds the configuration, registers it as a
    /// singleton `ConfigurationService` and checks the dependency graph, like the native
    /// `ApplicationBuilder::build`. Call it once per isolate, from the first request.
    pub fn build(mut self, env: &Env) -> Application {
        for load in self.env_configuration.drain(..) {
            load(env, &mut self.configuration);
        }
        let configuration = Arc::new(self.configuration.build());
        self.services.add_instance::<ConfigurationService>(configuration.clone(), ServiceType::Singleton);
        if self.validate_on_build {
            self.services.validate_registered_services(&configuration);
        }
        Application {
            router: self.router,
            middleware: self.middleware,
            services: self.services,
        }
    }
}

fn handler_of<F, Fut>(handler: F) -> Handler
where
    F: Fn(Request, RouteContext) -> Fut + 'static,
    Fut: Future<Output = Result<Response>> + 'static,
{
    Rc::new(move |req, ctx| Box::pin(handler(req, ctx)))
}
