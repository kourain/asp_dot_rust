use super::HttpContent;
use http::{HeaderMap, Method};

/// A request with a method, headers and content of its own.
#[derive(Clone)]
pub struct HttpRequestMessage {
    pub method: Method,
    /// An absolute address, or one relative to `HttpClientOptions::base_address`.
    pub request_uri: String,
    /// These replace the default headers of the client with the same name.
    pub headers: HeaderMap,
    pub content: HttpContent,
}

impl HttpRequestMessage {
    pub fn new(method: Method, request_uri: impl Into<String>) -> Self {
        Self {
            method,
            request_uri: request_uri.into(),
            headers: HeaderMap::new(),
            content: HttpContent::default(),
        }
    }

    pub fn with_content(mut self, content: impl Into<HttpContent>) -> Self {
        self.content = content.into();
        self
    }
}
