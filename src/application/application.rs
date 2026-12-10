use std::sync::Arc;

use crate::{
    ApplicationBuilder,
    configuration::WebApplicationConfig,
    hosted_service::ApplicationHostedService,
    http_listener::http::start_http_listener,
    logging::LOGGER,
    middleware::app_middlewares::ApplicationMiddlewaresBuilder,
    services::{configuration::ConfigurationService, routing::RoutingServiceBuilder, service_provider::ServiceProviderScope},
};

pub struct Application {
    #[cfg(feature = "https")]
    pub(crate) tls_config: Option<Arc<rustls::ServerConfig>>,
    pub service_provider: ServiceProviderScope,
    pub(crate) _middlewares: ApplicationMiddlewaresBuilder,
    pub(crate) _hosted_services: ApplicationHostedService,
    pub(crate) routing_builder: RoutingServiceBuilder,
}
impl Application {
    pub fn new(name: &str) -> ApplicationBuilder {
        ApplicationBuilder::new(name)
    }
    async fn run_bacground_service(hosted_services: ApplicationHostedService, service_provider: &ServiceProviderScope) {
        let hosted_services = futures::future::join_all(hosted_services.into_iter().map(|(name, factory)| async move { (name, factory(service_provider).await) })).await;
        for (name, mut service) in hosted_services {
            tokio::spawn(async move {
                LOGGER::info(format!("Starting background service: {}", name));
                service.invoke_async().await;
            });
        }
    }
    async fn prepare_service_provider(
        mut service_provider: ServiceProviderScope,
        mut routing_builder: RoutingServiceBuilder,
        middleware_builder: &ApplicationMiddlewaresBuilder,
    ) -> Arc<ServiceProviderScope> {
        let configuration = service_provider.get_service::<ConfigurationService>().await;
        let controllers = std::mem::take(&mut routing_builder.dependencies);
        let (routing_sv, open_api_sv) = routing_builder.build();
        service_provider.store_instance(Arc::new(routing_sv));
        service_provider.store_instace_if_exist(Arc::new(open_api_sv));
        service_provider.validate_startup_dependencies(&configuration, controllers.into_iter(), middleware_builder.declared_dependencies());
        drop(configuration);
        Arc::new(service_provider)
    }
    pub async fn run(self) {
        let Self {
            #[cfg(feature = "https")]
            tls_config,
            service_provider,
            _middlewares: middleware_builder,
            _hosted_services: hosted_services,
            routing_builder,
        } = self;
        let service_provider = Self::prepare_service_provider(service_provider, routing_builder, &middleware_builder).await;
        let middleware_pipeline = middleware_builder.build_pipeline(&service_provider).await;

        Self::run_bacground_service(hosted_services, &service_provider).await;
        let configuration = service_provider.get_service::<ConfigurationService>().await;
        let web = configuration.get::<WebApplicationConfig>().capture().unwrap();
        let http = start_http_listener(&web.ip, web.http_port.clone(), service_provider.clone(), middleware_pipeline.clone());
        #[cfg(feature = "https")]
        let result = {
            if !web.https_port.is_empty() {
                let tls_config = tls_config.expect("HTTPS ports require a loaded TLS certificate");
                let https = crate::http_listener::https::start_https_listener(&web.ip, web.https_port.clone(), service_provider, middleware_pipeline, tls_config);
                tokio::try_join!(http, https).map(|_| ())
            } else {
                http.await
            }
        };
        #[cfg(not(feature = "https"))]
        let result = http.await;

        if let Err(e) = result {
            panic!("Error occurred while running the application: {}", e);
        }
    }
}
