use crate::{
    Application,
    configuration::WebHostConfig,
    hosted_service::{ApplicationHostedService, ConfigurationWatcherBackgroundService, WebApplicationHostService},
    logging::LOGGER,
    middleware::app_middlewares::ApplicationMiddlewaresBuilder,
    services::{
        configuration::{ConfigurationService, ConfigurationServiceBuilder},
        routing::{RoutingService, RoutingServiceBuilder},
        service_provider::{ServiceProviderScope, ServiceType},
    },
};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::Arc,
};

pub struct ApplicationBuilder {
    pub configuration: ConfigurationServiceBuilder,
    pub service: ServiceProviderScope,
    pub(crate) hosted_services: ApplicationHostedService,
    pub(crate) routing_builder: RoutingServiceBuilder,
}

impl ApplicationBuilder {
    pub fn new(name: &str) -> Self {
        let mut configuration = ConfigurationServiceBuilder::new();
        configuration.insert::<WebHostConfig>(|web| {
            web.app_name = name.to_owned();
            web.run_id = uuid::Uuid::now_v7();
        });
        let app = Self {
            configuration,
            service: ServiceProviderScope::new(),
            hosted_services: Vec::new(),
            routing_builder: Default::default(),
        };
        LOGGER::info(format!("Initializing application builder: {}", name));
        app
    }

    #[track_caller]
    pub fn with_ip(&mut self, ip: impl Into<String>) -> &mut Self {
        let ip = ip.into().parse::<IpAddr>().expect("Invalid IP address format");
        self.configuration.update::<WebHostConfig>(move |web| {
            if web.ip.iter().any(IpAddr::is_unspecified) {
                web.ip.clear();
            }
            web.ip.insert(ip);
        });
        self
    }

    #[track_caller]
    pub fn with_loopback_ip(&mut self) -> &mut Self {
        self.with_ip("127.0.0.1")
    }
    /// Binds the application to all available network interfaces
    #[track_caller]
    pub fn with_any_ip(&mut self) -> &mut Self {
        self.configuration.update::<WebHostConfig>(|web| {
            web.ip.clear();
            web.ip.extend([IpAddr::V4(Ipv4Addr::UNSPECIFIED), IpAddr::V6(Ipv6Addr::UNSPECIFIED)]);
        });
        self
    }
    #[track_caller]
    pub fn with_http_port(&mut self, port: u16) -> &mut Self {
        // checked here and not in the closure, so the panic points to the caller
        if self.configuration.get::<WebHostConfig>().capture().unwrap().https_port.contains(&port) {
            panic!("Port {} is already in use by HTTPS. Please choose a different port for HTTP.", port);
        }
        self.configuration.update::<WebHostConfig>(move |web| {
            web.http_port.insert(port);
        });
        self
    }

    /// Registers an HTTPS port and loads the TLS certificate/private key
    /// used to serve it. Both files must be PEM-encoded.
    ///
    /// `cert_path` should contain the full certificate chain (leaf certificate
    /// first, followed by any intermediates). `key_path` should contain a
    /// single PKCS#8, PKCS#1 (RSA), or SEC1 (EC) private key.
    ///
    /// Note: only one certificate/key pair is currently supported per
    /// application. Calling this multiple times with different cert/key
    /// paths will overwrite the previously loaded TLS configuration — all
    /// registered HTTPS ports share the same certificate.
    ///
    /// Panics at build time (fail-fast) if the certificate or key file
    /// cannot be read or is malformed, so misconfiguration is caught at
    /// startup instead of on the first incoming HTTPS request.
    #[cfg(feature = "https")]
    #[track_caller]
    pub fn with_https_port(&mut self, port: u16, cert_path: impl AsRef<std::path::Path>, key_path: impl AsRef<std::path::Path>) -> &mut Self {
        let web = self.configuration.get::<WebHostConfig>().capture().unwrap();
        if web.http_port.contains(&port) {
            panic!("Port {} is already in use by HTTP. Please choose a different port for HTTPS.", port);
        }
        match crate::http_listener::https::build_tls_server_config(cert_path.as_ref(), key_path.as_ref()) {
            Ok(config) => {
                self.configuration.update::<WebHostConfig>(move |web| {
                    web.https_port.insert(port);
                    web.tls_config = Some(config.clone());
                });
            }
            Err(e) => panic!("Failed to load TLS certificate/key for HTTPS: {}", e),
        }
        self
    }

    pub fn build(mut self) -> Application {
        self.load_data_from_args();
        self.add_hosted_service::<WebApplicationHostService>();
        if self.configuration.has_watched_files() {
            self.add_hosted_service::<ConfigurationWatcherBackgroundService>();
        }
        self.configuration.update::<WebHostConfig>(|web| {
            if web.ip.is_empty() {
                web.ip.insert(IpAddr::V4(Ipv4Addr::LOCALHOST));
            }
            if web.http_port.is_empty() && (!cfg!(feature = "https") || web.https_port.is_empty()) {
                web.http_port.insert(8080);
            }
        });
        let mut service = self.service;
        service.add_instance::<ConfigurationService>(Arc::new(self.configuration.build()), ServiceType::Singleton);
        service.add_singleton::<RoutingService>();

        Application {
            service_provider: service,
            _middlewares: ApplicationMiddlewaresBuilder::new(),
            _hosted_services: self.hosted_services,
            routing_builder: self.routing_builder,
        }
    }
}
