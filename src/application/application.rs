use std::sync::{Arc, Weak};

use crate::{
    ApplicationBuilder,
    configuration::Environment,
    dependency_injection::{Dependency, DependencyInjectableService},
    hosted_service::ApplicationHostedService,
    middleware::{MiddlewareNext, app_middlewares::ApplicationMiddlewaresBuilder},
    services::{
        configuration::ConfigurationService,
        routing::RoutingServiceBuilder,
        service_provider::{ServiceProviderScope, ServiceType},
    },
};

pub(crate) struct ApplicationRuntime {
    // The provider owns this instance, so this reference must be weak.
    pub(crate) service_provider: Weak<ServiceProviderScope>,
    pub(crate) middleware_pipeline: MiddlewareNext,
}

#[async_trait::async_trait]
impl DependencyInjectableService for ApplicationRuntime {
    fn dependencies() -> Dependency {
        Dependency::default()
    }

    async fn inject(_: &ServiceProviderScope) -> Self {
        panic!("Application::run must register the application runtime instance");
    }
}

pub struct Application {
    pub(crate) environment: Environment,
    pub service_provider: ServiceProviderScope,
    pub(crate) _middlewares: ApplicationMiddlewaresBuilder,
    pub(crate) _hosted_services: ApplicationHostedService,
    pub(crate) routing_builder: RoutingServiceBuilder,
}
impl Application {
    pub fn new(name: &str) -> ApplicationBuilder {
        ApplicationBuilder::new(name)
    }

    /// The hosting environment selected when the application was built.
    pub fn environment(&self) -> Environment {
        self.environment
    }

    async fn prepare_service_provider(
        mut service_provider: ServiceProviderScope,
        mut routing_builder: RoutingServiceBuilder,
        middleware_builder: &ApplicationMiddlewaresBuilder,
    ) -> ServiceProviderScope {
        let configuration = service_provider.get_required_service::<ConfigurationService>().await;
        let controllers = std::mem::take(&mut routing_builder.dependencies);
        let (routing_sv, open_api_sv) = routing_builder.build();
        service_provider.store_instance(Arc::new(routing_sv));
        service_provider.store_instace_if_exist(Arc::new(open_api_sv));
        service_provider.validate_startup_dependencies(&configuration, controllers.into_iter(), middleware_builder.declared_dependencies());
        drop(configuration);
        service_provider
    }
    /// Runs the web host and the background services until the application stops: on Ctrl+C, SIGTERM, or
    /// `ApplicationLifetime::stop`. It then accepts no new connections, finishes the running requests, tells the
    /// background services to stop, and returns. `HostBuilder.shutdown_timeout` limits the whole shutdown, and a
    /// second signal ends it at once.
    ///
    /// # Panics
    /// When a port cannot be opened, or a background service panics.
    pub async fn run(self) {
        let Self {
            service_provider,
            _middlewares: middleware_builder,
            _hosted_services: hosted_services,
            routing_builder,
            ..
        } = self;
        let mut service_provider = Self::prepare_service_provider(service_provider, routing_builder, &middleware_builder).await;
        let middleware_pipeline = middleware_builder.build_pipeline(&service_provider).await;

        let service_provider = Arc::new_cyclic(|root| {
            service_provider.add_instance(
                Arc::new(ApplicationRuntime {
                    service_provider: root.clone(),
                    middleware_pipeline,
                }),
                ServiceType::Singleton,
            );
            service_provider
        });
        Self::run_hosted_services(hosted_services, &service_provider).await;
    }
}
