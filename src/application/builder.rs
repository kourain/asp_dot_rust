use crate::{
    Application,
    configuration::WebApplicationConfig,
    hosted_service::{ApplicationHostedService, ConfigurationWatcherBackgroundService},
    logging::LOGGER,
    middleware::app_middlewares::ApplicationMiddlewaresBuilder,
    services::ApplicationMetricService,
    services::{
        configuration::{ConfigurationService, ConfigurationServiceBuilder},
        routing::{RoutingService, RoutingServiceBuilder},
        service_provider::{ServiceProviderScope, ServiceType},
    },
};
use std::{collections::HashSet, net::IpAddr, sync::Arc};

pub struct ApplicationBuilder {
    pub web_config: WebApplicationConfig,
    pub configuration: ConfigurationServiceBuilder,
    pub service: ServiceProviderScope,
    pub(crate) hosted_services: ApplicationHostedService,
    pub(crate) routing_builder: RoutingServiceBuilder,
    #[cfg(feature = "https")]
    pub(crate) tls_config: Option<Arc<rustls::ServerConfig>>,
}

impl ApplicationBuilder {
    pub fn new(name: &str) -> Self {
        let app = Self {
            web_config: WebApplicationConfig {
                app_name: name.to_owned(),
                run_id: uuid::Uuid::now_v7(),
                ip: HashSet::new(),
                http_port: HashSet::new(),
                https_port: HashSet::new(),
            },
            configuration: ConfigurationServiceBuilder::new(),
            service: ServiceProviderScope::new(),
            hosted_services: Vec::new(),
            routing_builder: Default::default(),
            #[cfg(feature = "https")]
            tls_config: None,
        };
        LOGGER::info(format!("Initializing application builder: {}", name));
        app
    }

    #[track_caller]
    pub fn with_ip(&mut self, ip: impl Into<String>) -> &mut Self {
        if self.web_config.ip.contains(&"0.0.0.0".parse().unwrap()) || self.web_config.ip.contains(&"::".parse().unwrap()) {
            self.web_config.ip.clear();
        }
        self.web_config.ip.insert(ip.into().parse::<std::net::IpAddr>().expect("Invalid IP address format"));
        self
    }

    #[track_caller]
    pub fn with_loopback_ip(&mut self) -> &mut Self {
        if self.web_config.ip.contains(&"0.0.0.0".parse().unwrap()) || self.web_config.ip.contains(&"::".parse().unwrap()) {
            self.web_config.ip.clear();
        }
        self.web_config.ip.insert("127.0.0.1".parse().unwrap());
        self
    }
    /// Binds the application to all available network interfaces
    #[track_caller]
    pub fn with_any_ip(&mut self) -> &mut Self {
        self.web_config.ip.clear();
        self.web_config.ip.insert("0.0.0.0".parse().unwrap());
        self.web_config.ip.insert("::".parse().unwrap());
        self
    }
    #[track_caller]
    pub fn with_http_port(&mut self, port: u16) -> &mut Self {
        if self.web_config.https_port.contains(&port) {
            panic!("Port {} is already in use by HTTPS. Please choose a different port for HTTP.", port);
        }
        self.web_config.http_port.insert(port);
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
        if self.web_config.http_port.contains(&port) {
            panic!("Port {} is already in use by HTTP. Please choose a different port for HTTPS.", port);
        }
        match crate::http_listener::https::build_tls_server_config(cert_path.as_ref(), key_path.as_ref()) {
            Ok(config) => {
                self.tls_config = Some(config);
                self.web_config.https_port.insert(port);
            }
            Err(e) => panic!("Failed to load TLS certificate/key for HTTPS: {}", e),
        }
        self
    }

    pub fn build(mut self) -> Application {
        self.load_data_from_args();
        if self.configuration.has_watched_files() {
            self.add_hosted_service::<ConfigurationWatcherBackgroundService>();
        }
        if self.web_config.ip.is_empty() {
            self.web_config.ip.insert(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        }
        if self.web_config.http_port.is_empty() && (!cfg!(feature = "https") || self.web_config.https_port.is_empty()) {
            self.web_config.http_port.insert(8080);
        }
        self.configuration.insert_value(self.web_config);
        let mut service = self.service;
        service.add_singleton::<ApplicationMetricService>();
        service.add_instance::<ConfigurationService>(Arc::new(self.configuration.build()), ServiceType::Singleton);
        service.add_singleton::<RoutingService>();

        Application {
            #[cfg(feature = "https")]
            tls_config: self.tls_config,
            service_provider: service,
            _middlewares: ApplicationMiddlewaresBuilder::new(),
            _hosted_services: self.hosted_services,
            routing_builder: self.routing_builder,
        }
    }
}
