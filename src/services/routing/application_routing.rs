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
    pub fn map<F>(&mut self, path: impl Into<String>, handler: F) -> &mut Self
    where
        F: AsyncFnOnce(&mut HttpContext) + for<'a> SendEndpointCall<'a> + Clone + Send + Sync + 'static,
    {
        self.routing_builder.add_endpoint(path.into(), handler);
        self
    }
}
