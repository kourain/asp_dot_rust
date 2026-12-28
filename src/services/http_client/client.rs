use super::{HttpClientOptions, HttpContent, HttpRequestError, HttpRequestMessage, HttpResponseMessage, handler::Handler, response::Exchange};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, StatusCode,
    header::{ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_ENCODING, CONTENT_LANGUAGE, CONTENT_LENGTH, CONTENT_LOCATION, CONTENT_TYPE, COOKIE, HOST, LOCATION, PROXY_AUTHORIZATION, TRANSFER_ENCODING, USER_AGENT},
};
use http_body_util::Full;
use serde::{Serialize, de::DeserializeOwned};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use url::Url;

/// Headers that describe the content, so they go when a redirect drops it.
const CONTENT_HEADERS: [HeaderName; 6] = [CONTENT_TYPE, CONTENT_LENGTH, CONTENT_ENCODING, CONTENT_LANGUAGE, CONTENT_LOCATION, TRANSFER_ENCODING];

/// Sends requests to other servers. Get one from `HttpClientFactory::create_client`.
///
/// Dropping a returned future cancels its request.
#[derive(Clone)]
pub struct HttpClient {
    options: Arc<HttpClientOptions>,
    handler: Arc<Handler>,
}

impl HttpClient {
    pub(super) fn new(options: HttpClientOptions, handler: Arc<Handler>) -> Self {
        Self { options: Arc::new(options), handler }
    }

    pub async fn get_async(&self, request_uri: impl Into<String>) -> Result<HttpResponseMessage, HttpRequestError> {
        self.send_async(HttpRequestMessage::new(Method::GET, request_uri)).await
    }

    pub async fn delete_async(&self, request_uri: impl Into<String>) -> Result<HttpResponseMessage, HttpRequestError> {
        self.send_async(HttpRequestMessage::new(Method::DELETE, request_uri)).await
    }

    pub async fn post_async(&self, request_uri: impl Into<String>, content: impl Into<HttpContent>) -> Result<HttpResponseMessage, HttpRequestError> {
        self.send_async(HttpRequestMessage::new(Method::POST, request_uri).with_content(content)).await
    }

    pub async fn put_async(&self, request_uri: impl Into<String>, content: impl Into<HttpContent>) -> Result<HttpResponseMessage, HttpRequestError> {
        self.send_async(HttpRequestMessage::new(Method::PUT, request_uri).with_content(content)).await
    }

    pub async fn patch_async(&self, request_uri: impl Into<String>, content: impl Into<HttpContent>) -> Result<HttpResponseMessage, HttpRequestError> {
        self.send_async(HttpRequestMessage::new(Method::PATCH, request_uri).with_content(content)).await
    }

    /// Returns the body of a successful response as text.
    pub async fn get_string_async(&self, request_uri: impl Into<String>) -> Result<String, HttpRequestError> {
        self.get_async(request_uri).await?.ensure_success_status_code()?.read_as_string_async().await
    }

    /// Returns the JSON body of a successful response.
    pub async fn get_from_json_async<T: DeserializeOwned>(&self, request_uri: impl Into<String>) -> Result<T, HttpRequestError> {
        self.get_async(request_uri).await?.ensure_success_status_code()?.read_from_json_async().await
    }

    pub async fn post_as_json_async<T: Serialize + ?Sized>(&self, request_uri: impl Into<String>, value: &T) -> Result<HttpResponseMessage, HttpRequestError> {
        self.post_async(request_uri, HttpContent::json(value)?).await
    }

    pub async fn put_as_json_async<T: Serialize + ?Sized>(&self, request_uri: impl Into<String>, value: &T) -> Result<HttpResponseMessage, HttpRequestError> {
        self.put_async(request_uri, HttpContent::json(value)?).await
    }

    /// Sends a request and returns when the response headers have arrived. Any status is a response, use
    /// `ensure_success_status_code` to turn the others into an error.
    pub async fn send_async(&self, request: HttpRequestMessage) -> Result<HttpResponseMessage, HttpRequestError> {
        let HttpRequestMessage { mut method, request_uri, mut headers, mut content } = request;
        let mut address = self.resolve(&request_uri)?;
        for name in self.options.default_request_headers.keys() {
            if !headers.contains_key(name) {
                for value in self.options.default_request_headers.get_all(name) {
                    headers.append(name, value.clone());
                }
            }
        }
        if let Some(content_type) = content.content_type.take() {
            headers.entry(CONTENT_TYPE).or_insert(content_type);
        }
        let connections = self.handler.connections(&self.options)?;
        let timeout = Duration::from_secs(self.options.timeout);
        let deadline = if timeout.is_zero() { None } else { Instant::now().checked_add(timeout) };
        let mut redirects = 0;
        loop {
            let exchange = Exchange { address, deadline, limit: self.options.max_response_content_buffer_size };
            let mut message = http::Request::new(Full::new(content.bytes.clone()));
            *message.method_mut() = method.clone();
            *message.uri_mut() = exchange.address.as_str().parse().map_err(|_| HttpRequestError::InvalidAddress("it cannot be sent".to_owned()))?;
            *message.headers_mut() = headers.clone();
            let response = exchange.run(connections.request(message)).await?;
            let target = match self.options.allow_auto_redirect && redirects < self.options.max_automatic_redirections {
                true => redirect_target(&exchange.address, response.status(), response.headers())?,
                false => None,
            };
            let Some(target) = target else {
                return Ok(HttpResponseMessage::new(response, exchange));
            };
            redirects += 1;
            let drops_content = match response.status() {
                StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND => method == Method::POST,
                StatusCode::SEE_OTHER => method != Method::GET && method != Method::HEAD,
                _ => false,
            };
            if drops_content {
                method = Method::GET;
                content = HttpContent::default();
                CONTENT_HEADERS.iter().for_each(|name| _ = headers.remove(name));
            }
            if target.origin() != exchange.address.origin() {
                keep_public_headers(&mut headers, &self.options.default_request_headers);
            }
            address = target;
        }
    }

    fn resolve(&self, request_uri: &str) -> Result<Url, HttpRequestError> {
        let resolved = match &self.options.base_address {
            None => Url::parse(request_uri).map_err(|error| match error {
                url::ParseError::RelativeUrlWithoutBase => HttpRequestError::InvalidAddress("a relative address needs a client with a base_address".to_owned()),
                error => HttpRequestError::InvalidAddress(error.to_string()),
            })?,
            Some(base) => {
                let base = Url::parse(base).map_err(|error| HttpRequestError::InvalidOptions(format!("base_address: {error}")))?;
                base.join(request_uri).map_err(|error| HttpRequestError::InvalidAddress(error.to_string()))?
            }
        };
        sendable(resolved)
    }
}

/// Leaves out what a request does not send, and refuses other schemes than HTTP and HTTPS.
fn sendable(mut address: Url) -> Result<Url, HttpRequestError> {
    if !matches!(address.scheme(), "http" | "https") {
        return Err(HttpRequestError::InvalidAddress(format!("the scheme `{}` is not supported", address.scheme())));
    }
    address.set_fragment(None);
    let _ = address.set_username("");
    let _ = address.set_password(None);
    Ok(address)
}

/// The next address, or `None` when the response is not a redirect to follow.
fn redirect_target(from: &Url, status: StatusCode, headers: &HeaderMap) -> Result<Option<Url>, HttpRequestError> {
    if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
        return Ok(None);
    }
    let Some(location) = headers.get(LOCATION) else {
        return Ok(None);
    };
    let invalid = || HttpRequestError::InvalidAddress(format!("{} redirects to an invalid address", from.origin().ascii_serialization()));
    let location = std::str::from_utf8(location.as_bytes()).map_err(|_| invalid())?;
    let target = sendable(from.join(location).map_err(|_| invalid())?)?;
    let is_downgrade = from.scheme() == "https" && target.scheme() == "http";
    Ok((!is_downgrade).then_some(target))
}

/// Another server must not get the credentials that were meant for the first one. A default header can be an API key
/// under any name.
fn keep_public_headers(headers: &mut HeaderMap, defaults: &HeaderMap) {
    for name in [AUTHORIZATION, PROXY_AUTHORIZATION, COOKIE, HOST] {
        headers.remove(name);
    }
    let is_public = |name: &HeaderName| [ACCEPT, ACCEPT_LANGUAGE, USER_AGENT].contains(name) || !defaults.contains_key(name);
    let private: Vec<_> = headers.iter().filter(|(name, value)| HeaderValue::is_sensitive(value) || !is_public(name)).map(|(name, _)| name.clone()).collect();
    for name in private {
        headers.remove(name);
    }
}
