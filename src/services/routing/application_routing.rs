use crate::{
    Application, ApplicationBuilder,
    http_context::HttpContext,
    logging::LOGGER,
    services::routing::{RoutingServiceBuilder, SendEndpointCall},
};

pub struct ControllerBootstrapRegistration {
    pub bootstrap: fn(&mut RoutingServiceBuilder),
}

inventory::collect!(ControllerBootstrapRegistration);

impl RoutingServiceBuilder {
    pub(crate) fn bootstrap_controllers(&mut self) {
        LOGGER::info("Bootstrapping controllers...");
        for registration in inventory::iter::<ControllerBootstrapRegistration> {
            (registration.bootstrap)(self);
        }
    }
}

impl ApplicationBuilder {
    pub fn add_controllers(&mut self) -> &mut Self {
        self.routing_builder.bootstrap_controllers();
        self
    }
}

impl Application {
    /// Registers an endpoint for any HTTP method matching the route pattern.
    #[track_caller]
    pub fn map<F>(&mut self, path: impl Into<String>, handler: F) -> &mut Self
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.routing_builder.add_endpoint(path.into(), handler);
        self
    }
}
