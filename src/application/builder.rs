use std::{collections::HashSet, net::IpAddr, sync::Arc};

use crate::{
    Application,
    hosted_service::{ApplicationHostedService, ConfigurationWatcherBackgroundService},
    logging::LOGGER,
    middleware::app_middlewares::ApplicationMiddlewaresBuilder,
    services::{
        configuration::ConfigurationService,
        routing::{RoutingService, RoutingServiceBuilder},
        service_provider::{ServiceType, service_provider_scope::ServiceProviderScope},
    },
};

pub struct ApplicationBuilder {
    pub name: String,
    pub ip: HashSet<IpAddr>,
    pub http_port: HashSet<u16>,
    pub https_port: HashSet<u16>,
    pub configuration: ConfigurationService,
    pub service: ServiceProviderScope,
    pub(crate) hosted_services: ApplicationHostedService,
    pub(crate) routing_builder: RoutingServiceBuilder,
}

impl ApplicationBuilder {
    pub fn new(name: &str) -> Self {
        let app = Self {
            name: name.to_string(),
            ip: HashSet::new(),
            http_port: HashSet::new(),
            https_port: HashSet::new(),
            configuration: ConfigurationService::new(),
            service: ServiceProviderScope::new(),
            hosted_services: Vec::new(),
            routing_builder: Default::default(),
        };
        LOGGER::info(format!("Initializing application builder: {}", name));
        app
    }

    #[track_caller]
    pub fn with_ip(&mut self, ip: impl Into<String>) -> &mut Self {
        if self.ip.contains(&"0.0.0.0".parse().unwrap()) || self.ip.contains(&"::".parse().unwrap()) {
            self.ip.clear();
        }
        self.ip.insert(ip.into().parse::<std::net::IpAddr>().expect("Invalid IP address format"));
        self
    }

    #[track_caller]
    pub fn with_loopback_ip(&mut self) -> &mut Self {
        if self.ip.contains(&"0.0.0.0".parse().unwrap()) || self.ip.contains(&"::".parse().unwrap()) {
            self.ip.clear();
        }
        self.ip.insert("127.0.0.1".parse().unwrap());
        self
    }
    /// Binds the application to all available network interfaces
    #[track_caller]
    pub fn with_any_ip(&mut self) -> &mut Self {
        self.ip.clear();
        self.ip.insert("0.0.0.0".parse().unwrap());
        self.ip.insert("::".parse().unwrap());
        self
    }
    #[track_caller]
    pub fn with_http_port(&mut self, port: u16) -> &mut Self {
        if self.https_port.contains(&port) {
            panic!("Port {} is already in use by HTTPS. Please choose a different port for HTTP.", port);
        }
        self.http_port.insert(port);
        self
    }

    #[track_caller]
    pub fn with_https_port(&mut self, port: u16) -> &mut Self {
        if self.http_port.contains(&port) {
            panic!("Port {} is already in use by HTTP. Please choose a different port for HTTPS.", port);
        }
        self.https_port.insert(port);
        LOGGER::warn("HTTPS require asp_dot_rust 3.0.0 or later, which is not yet released. Please remove the `--https-port` argument or wait for the release.");
        self
    }

    pub fn build(mut self) -> Application {
        self.load_data_from_args();
        if !self.configuration.watched_files().is_empty() {
            self.add_hosted_service::<ConfigurationWatcherBackgroundService>();
        }
        let mut service = self.service;
        service.add_instance::<ConfigurationService>(Arc::new(self.configuration), ServiceType::Singleton);
        service.add_singleton::<RoutingService>();
        Application {
            name: self.name,
            ip: self.ip,
            http_port: self.http_port,
            https_port: self.https_port,
            service_provider: service,
            _middlewares: ApplicationMiddlewaresBuilder::new(),
            _hosted_services: self.hosted_services,
            routing_builder: self.routing_builder,
            runner_id: uuid::Uuid::now_v7(),
        }
    }
}
