use std::time::Duration;

use crate::dependency_injection::ServiceProviderOptions;

/// Host-level settings applied by `ApplicationBuilder::build()` and `Application::run()`.
///
/// `ApplicationBuilder::new()` registers it in `builder.configuration`.
/// Change it with `builder.configuration.update::<HostBuilder>(...)` and
/// read it with `CfgRequire<HostBuilder>`.
#[derive(Debug, Clone)]
pub struct HostBuilder {
    /// Options for the application's DI container. Both checks default to enabled.
    pub service_provider: ServiceProviderOptions,
    /// The longest time to finish requests and background services when the application stops, 30 seconds by default.
    pub shutdown_timeout: Duration,
}

impl Default for HostBuilder {
    fn default() -> Self {
        Self {
            service_provider: ServiceProviderOptions::default(),
            shutdown_timeout: Duration::from_secs(30),
        }
    }
}
