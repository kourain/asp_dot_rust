use http::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Deserializer, de::Error};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

/// The options of the named clients, from the TOML section `http_clients`.
#[derive(Clone, Default, Deserialize)]
pub struct HttpClientFactoryOptions(pub HashMap<String, HttpClientOptions>);

/// The options of one client, for example from the TOML section `[http_clients.github]`.
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HttpClientOptions {
    /// The address that relative request addresses start from. End it with a slash to keep its last segment.
    pub base_address: Option<String>,
    /// Headers for every request that does not set them itself.
    #[serde(deserialize_with = "read_headers")]
    pub default_request_headers: HeaderMap,
    /// Seconds for a whole request, including redirects and the response body. Zero disables the limit.
    pub timeout: u64,
    /// Follow redirects, except from HTTPS to HTTP.
    pub allow_auto_redirect: bool,
    /// The most redirects to follow for one request. The response after the last one is returned as it is.
    pub max_automatic_redirections: usize,
    /// The most bytes that a method reading a whole response body accepts.
    pub max_response_content_buffer_size: usize,
    /// Seconds until new requests use new connections, which look up the server name again. Zero disables this.
    pub handler_lifetime: u64,
    /// A PEM file with certificates to trust in addition to those of the operating system. It is read once.
    pub root_certificates: Option<PathBuf>,
}

impl Default for HttpClientOptions {
    fn default() -> Self {
        Self {
            base_address: None,
            default_request_headers: HeaderMap::new(),
            timeout: 100,
            allow_auto_redirect: true,
            max_automatic_redirections: 50,
            max_response_content_buffer_size: i32::MAX as usize,
            handler_lifetime: 120,
            root_certificates: None,
        }
    }
}

/// The error names the header without its value, which can be a secret.
fn read_headers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HeaderMap, D::Error> {
    let mut headers = HeaderMap::new();
    for (name, value) in BTreeMap::<String, String>::deserialize(deserializer)? {
        let header = HeaderName::try_from(name.as_str()).map_err(|_| D::Error::custom(format!("`{name}` is not a header name")))?;
        let value = HeaderValue::try_from(value).map_err(|_| D::Error::custom(format!("the value of `{name}` is not a header value")))?;
        headers.insert(header, value);
    }
    Ok(headers)
}
