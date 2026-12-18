use crate::dependency_injection::ServiceProviderOptions;

/// Host-level settings applied by `ApplicationBuilder::build()`.
///
/// `ApplicationBuilder::new()` registers it in `builder.configuration`.
/// Change it with `builder.configuration.update::<HostBuilder>(...)` and
/// read it with `CfgRequire<HostBuilder>`.
#[derive(Debug, Clone, Default)]
pub struct HostBuilder {
    /// Options for the application's DI container. Both checks default to enabled.
    pub service_provider: ServiceProviderOptions,
}
