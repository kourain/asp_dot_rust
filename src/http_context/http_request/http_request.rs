use crate::{services::routing::{DecodableValue, ResolvedRoute}, utils::ReadOnlyInternal};
use http::{HeaderMap, Uri};
use hyper::body::Incoming;
use std::sync::Arc;
use ulid::Ulid;

use crate::utils::BufferStream;
use http_body_util::Limited;

pub struct HttpRequest {
    pub connection_id: Arc<Ulid>,
    pub request_id: ReadOnlyInternal<Ulid>,
    pub http_version: http::Version,
    pub method: http::Method,
    pub uri: Uri,
    pub extensions: http::Extensions,
    pub headers: HeaderMap<http::HeaderValue>,
    /// Request body: live stream or in-memory buffer after `enable_buffering`.
    /// Reading more than `max_body_size` bytes from the stream fails with `LengthLimitError`.
    pub body: BufferStream<Limited<Incoming>>,
    pub client_socket_addr: std::net::SocketAddr,
    pub local_socket_addr: std::net::SocketAddr,
    pub routing_info: ResolvedRoute,
}

impl HttpRequest {
    /// Move the `http::Request<Incoming>` into `HttpRequest`, extracting the necessary fields.
    pub fn from_http(
        http: http::Request<Incoming>,
        route: ResolvedRoute,
        max_body_size: usize,
        client_socket_addr: std::net::SocketAddr,
        local_socket_addr: std::net::SocketAddr,
        connection_id: Arc<Ulid>,
    ) -> Self {
        let (part, body) = http.into_parts();
        Self {
            connection_id,
            request_id: ReadOnlyInternal::new(Ulid::generate()),
            method: part.method,
            uri: part.uri,
            http_version: part.version,
            body: BufferStream::new(Limited::new(body, max_body_size)),
            extensions: part.extensions,
            headers: part.headers,
            client_socket_addr,
            local_socket_addr,
            routing_info: route,
        }
    }

    /// Cache the body in memory as it is read so it can be re-read (ASP.NET `Request.EnableBuffering`).
    ///
    /// After this call, [`seek_body`](Self::seek_body)`(0)` resets the read position.
    pub fn enable_buffering(&mut self) {
        self.body.enable_buffering();
    }

    /// Set the body read position (only after buffering). Use `0` to read again from the start.
    pub fn seek_body(&mut self, pos: usize) -> Result<(), String> {
        self.body.seek(std::io::SeekFrom::Start(pos as u64)).map(|_| ()).map_err(|e| e.to_string())
    }

    /// The matched endpoint
    pub fn get_endpoint(&self) -> Option<&crate::services::routing::Endpoint> {
        match &self.routing_info.route_info {
            crate::services::routing::RoutingResult::Found(route) => Some(route),
            _ => None,
        }
    }

    pub fn raw_path(&self) -> &str {
        self.uri.path()
    }

    /// the url decoded path
    /// ```no_run
    /// assert_eq!("/path/with%20space", "/path/with space");
    /// assert_eq!("/path/with%2Fsplit", "/path/with%2Fsplit");
    /// ```
    pub fn path(&self) -> std::borrow::Cow<'_, str> {
        super::path::decoded_path(self.raw_path())
    }

    pub fn query_string(&self) -> &str {
        self.uri.query().unwrap_or("")
    }

    pub fn route_values(&self) -> &std::collections::HashMap<String, DecodableValue<String>> {
        &self.routing_info.route_values
    }

    pub fn query_values(&self) -> &std::collections::HashMap<String, DecodableValue<String>> {
        &self.routing_info.query_values
    }
}
