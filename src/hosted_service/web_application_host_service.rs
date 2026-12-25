use std::{any::type_name, io, sync::Arc};

use async_trait::async_trait;

use crate::{
    application::ApplicationRuntime,
    configuration::{HyperConfig, WebHostConfig},
    dependency_injection::Serv,
    hosted_service::{ApplicationLifetime, BackGroundService, CancellationToken},
    http_listener::{http::start_http_listener, hyper::ServerLimits},
    services::configuration::ConfigurationService,
};

pub(crate) struct WebApplicationHostService {
    runtime: Serv<ApplicationRuntime>,
    configuration: Serv<ConfigurationService>,
    lifetime: Serv<ApplicationLifetime>,
}

#[asp_dot_rust_macros::inject]
impl WebApplicationHostService {
    fn new(runtime: Serv<ApplicationRuntime>, configuration: Serv<ConfigurationService>, lifetime: Serv<ApplicationLifetime>) -> Self {
        Self { runtime, configuration, lifetime }
    }
}

impl WebApplicationHostService {
    async fn serve(&self) -> io::Result<()> {
        let service_provider = self.runtime.service_provider.upgrade().expect("the root service provider must outlive the web host");
        let pipeline = &self.runtime.middleware_pipeline;
        let web = self.configuration.get::<WebHostConfig>().capture().unwrap();
        let limits = ServerLimits::new(&self.configuration.get::<HyperConfig>().capture().unwrap_or_default());
        let stopping = self.lifetime.stopping();
        let http = start_http_listener(&web.ip, web.http_port.clone(), Arc::clone(&service_provider), pipeline.clone(), &limits, stopping.clone());
        #[cfg(feature = "https")]
        if !web.https_port.is_empty() {
            let tls_config = web.tls_config.clone().ok_or_else(|| io::Error::other("HTTPS ports require a loaded TLS certificate"))?;
            let https = crate::http_listener::https::start_https_listener(&web.ip, web.https_port.clone(), service_provider, pipeline.clone(), tls_config, &limits, stopping);
            tokio::try_join!(http, https)?;
            return Ok(());
        }

        http.await
    }
}

#[async_trait]
impl BackGroundService for WebApplicationHostService {
    /// The token is cancelled when this service returns. The listeners stop with `ApplicationLifetime::stopping`.
    async fn invoke_with_token_async(&mut self, _: CancellationToken) {
        let _stopped = self.lifetime.web_host_stopped.clone().drop_guard();
        if let Err(error) = self.serve().await {
            panic!("{}: {error}", type_name::<Self>());
        }
    }
}
