use super::{HttpClient, HttpClientFactoryOptions, handler::Handler};
use crate::{dependency_injection::CfgReload, macros::inject};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Creates clients that share the connections of their name, like `IHttpClientFactory` in ASP.NET Core.
/// Register it with `builder.add_http_client()` or `builder.add_named_http_client(..)`.
pub struct HttpClientFactory {
    options: CfgReload<HttpClientFactoryOptions>,
    /// By name. All names without options share the entry `None`.
    handlers: Mutex<HashMap<Option<String>, Arc<Handler>>>,
}

#[inject]
impl HttpClientFactory {
    fn new(options: CfgReload<HttpClientFactoryOptions>) -> Self {
        Self { options, handlers: Mutex::default() }
    }
}

impl HttpClientFactory {
    /// Returns a client with the current options of `name`, or with the default options when the name has none.
    /// Creating a client is cheap, and a client can be kept.
    pub fn create_client(&self, name: &str) -> HttpClient {
        let all = self.options.capture();
        let options = all.0.as_ref().and_then(|all| all.0.get(name).cloned());
        let key = options.is_some().then(|| name.to_owned());
        let handler = self.handlers.lock().unwrap().entry(key).or_default().clone();
        HttpClient::new(options.unwrap_or_default(), handler)
    }
}
