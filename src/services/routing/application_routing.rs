use std::ops::{Deref, DerefMut};

use crate::{
    Application,
    http_context::HttpContext,
    services::routing::SendEndpointCall,
};

#[cfg(feature = "controller")]
use crate::{ApplicationBuilder, logging::LOGGER, services::routing::RoutingServiceBuilder};

#[cfg(feature = "controller")]
pub struct ControllerBootstrapRegistration {
    pub bootstrap: fn(&mut RoutingServiceBuilder),
}

#[cfg(feature = "controller")]
inventory::collect!(ControllerBootstrapRegistration);

#[cfg(feature = "controller")]
impl RoutingServiceBuilder {
    pub(crate) fn bootstrap_controllers(&mut self) {
        LOGGER::info("Bootstrapping controllers...");
        for registration in inventory::iter::<ControllerBootstrapRegistration> {
            (registration.bootstrap)(self);
        }
    }
}

#[cfg(feature = "controller")]
impl ApplicationBuilder {
    pub fn add_controllers(&mut self) -> &mut Self {
        self.routing_builder.bootstrap_controllers();
        self
    }
}

impl Application {
    /// Registers an endpoint for any HTTP method matching the route pattern.
    #[track_caller]
    pub fn map<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_endpoint(&path.into(), Vec::new(), handler)
    }

    /// Registers an endpoint for GET requests. It also answers HEAD when the path has no HEAD endpoint.
    #[track_caller]
    pub fn map_get<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_methods(path, ["GET"], handler)
    }

    /// Registers an endpoint for POST requests.
    #[track_caller]
    pub fn map_post<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_methods(path, ["POST"], handler)
    }

    /// Registers an endpoint for PUT requests.
    #[track_caller]
    pub fn map_put<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_methods(path, ["PUT"], handler)
    }

    /// Registers an endpoint for PATCH requests.
    #[track_caller]
    pub fn map_patch<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_methods(path, ["PATCH"], handler)
    }

    /// Registers an endpoint for DELETE requests.
    #[track_caller]
    pub fn map_delete<F>(&mut self, path: impl Into<String>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.map_methods(path, ["DELETE"], handler)
    }

    /// Registers an endpoint for the listed HTTP methods, such as `["GET", "QUERY"]`.
    ///
    /// # Panics
    /// When there is no method, a name is invalid, or the path already has an endpoint for one of them.
    #[track_caller]
    pub fn map_methods<F>(&mut self, path: impl Into<String>, methods: impl IntoIterator<Item = impl AsRef<str>>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        let path = path.into();
        let mut parsed = Vec::new();
        for method in methods {
            match method.as_ref().to_uppercase().parse() {
                Ok(method) => parsed.push(method),
                Err(error) => panic!("Invalid HTTP method {:?} for mapped endpoint {path}: {error}", method.as_ref()),
            }
        }
        assert!(!parsed.is_empty(), "Mapped endpoint {path} requires at least one HTTP method");
        self.map_endpoint(&path, parsed, handler)
    }

    #[track_caller]
    fn map_endpoint<F>(&mut self, path: &str, methods: Vec<http::Method>, handler: F) -> RouteHandlerBuilder<'_>
    where
        F: for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        let pattern = self.routing_builder.add_endpoint(path, &methods, handler);
        RouteHandlerBuilder { application: self, pattern, methods }
    }
}

/// The endpoint that `Application::map`, `map_get` or a similar method registered. Attach metadata to it, or go on
/// with the methods of the `Application`.
pub struct RouteHandlerBuilder<'a> {
    application: &'a mut Application,
    pattern: String,
    /// Empty when the endpoint accepts any method.
    methods: Vec<http::Method>,
}

impl RouteHandlerBuilder<'_> {
    /// Attaches a value to the endpoint, like `#[attr(key = value)]` on a controller action. Middleware reads it with
    /// `ctx.get_endpoint()`. A later value for the same key replaces it.
    ///
    /// ```no_run
    /// # fn map(app: &mut asp_dot_rust::Application) {
    /// app.map_get("/health", async |_| {}).with_metadata("anonymous", true);
    /// # }
    /// ```
    pub fn with_metadata<V: Clone + Send + Sync + 'static>(self, key: &'static str, value: V) -> Self {
        self.application.routing_builder.add_metadata(&self.pattern, &self.methods, key, value);
        self
    }
}

/// Lets a chain go on with the application, as in `app.map_get("/health", health).use_cors()`.
impl Deref for RouteHandlerBuilder<'_> {
    type Target = Application;

    fn deref(&self) -> &Application {
        self.application
    }
}

impl DerefMut for RouteHandlerBuilder<'_> {
    fn deref_mut(&mut self) -> &mut Application {
        self.application
    }
}
