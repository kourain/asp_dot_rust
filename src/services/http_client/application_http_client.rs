use super::{HttpClientFactory, HttpClientFactoryOptions, HttpClientOptions};
use crate::{ApplicationBuilder, services::configuration::CfgEntryAllowReloadFile};

impl ApplicationBuilder {
    /// Registers `HttpClientFactory`. Its named clients come from the TOML section `http_clients` and from
    /// `add_named_http_client`.
    pub fn add_http_client(&mut self) -> &mut Self {
        if !self.configuration.contains::<HttpClientFactoryOptions>() {
            self.configuration.configure_default_entry::<HttpClientFactoryOptions>("http_clients", CfgEntryAllowReloadFile::AllowedAll);
        }
        if !self.service.contains_service::<HttpClientFactory>() {
            self.service.add_singleton::<HttpClientFactory>();
        }
        self
    }

    /// Registers `HttpClientFactory` and changes the options of one client. The changes also apply after the
    /// values of a TOML file.
    pub fn add_named_http_client(&mut self, name: impl Into<String>, configure: impl Fn(&mut HttpClientOptions) + Send + Sync + 'static) -> &mut Self {
        let name = name.into();
        self.add_http_client();
        self.configuration
            .update::<HttpClientFactoryOptions>(move |options| configure(options.0.entry(name.clone()).or_default()));
        self
    }
}
