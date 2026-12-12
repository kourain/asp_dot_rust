use std::{any::type_name, io, sync::Arc};

use async_trait::async_trait;

use crate::{
    application::ApplicationRuntime,
    configuration::{HyperConfig, WebHostConfig},
    dependency_injection::Serv,
    hosted_service::BackGroundService,
    http_listener::{http::start_http_listener, hyper::ServerLimits},
    services::configuration::ConfigurationService,
};

pub(crate) struct WebApplicationHostService {
    runtime: Serv<ApplicationRuntime>,
    configuration: Serv<ConfigurationService>,
}

#[asp_dot_rust_macros::inject]
impl WebApplicationHostService {
    fn new(runtime: Serv<ApplicationRuntime>, configuration: Serv<ConfigurationService>) -> Self {
        Self { runtime, configuration }
    }
}

impl WebApplicationHostService {
    async fn serve(&self) -> io::Result<()> {
        let service_provider = self.runtime.service_provider.upgrade().expect("the root service provider must outlive the web host");
        let pipeline = &self.runtime.middleware_pipeline;
        let web = self.configuration.get::<WebHostConfig>().capture().unwrap();
        let limits = ServerLimits::new(&self.configuration.get::<HyperConfig>().capture().unwrap_or_default());
        let http = start_http_listener(&web.ip, web.http_port.clone(), Arc::clone(&service_provider), pipeline.clone(), &limits);
        #[cfg(feature = "https")]
        if !web.https_port.is_empty() {
            let tls_config = web.tls_config.clone().ok_or_else(|| io::Error::other("HTTPS ports require a loaded TLS certificate"))?;
            let https = crate::http_listener::https::start_https_listener(&web.ip, web.https_port.clone(), service_provider, pipeline.clone(), tls_config, &limits);
            tokio::try_join!(http, https)?;
            return Ok(());
        }

        http.await
    }
}

#[async_trait]
impl BackGroundService for WebApplicationHostService {
    async fn invoke_async(&mut self) {
        if let Err(error) = self.serve().await {
            panic!("{}: {error}", type_name::<Self>());
        }
    }
}
