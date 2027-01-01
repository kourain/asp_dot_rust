use crate::{AspResult, http_context::TlsClientHello, services::routing::{DecodableValue, ResolvedRoute}, utils::ReadOnlyInternal};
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
    /// `http` or `https`, as the server received the request. Middleware behind a trusted proxy can replace it
    /// with the scheme that the client used.
    pub scheme: http::uri::Scheme,
    pub uri: Uri,
    pub extensions: http::Extensions,
    pub headers: HeaderMap<http::HeaderValue>,
    /// Live request body. [`enable_buffering`](Self::enable_buffering) caches subsequent reads for replay.
    /// Reading more than `max_body_size` bytes returns an error with `LengthLimitError` in its source chain.
    pub body: BufferStream<Limited<Incoming>>,
    pub client_socket_addr: std::net::SocketAddr,
    pub local_socket_addr: std::net::SocketAddr,
    pub routing_info: ResolvedRoute,
    pub(crate) tls_client_hello: Option<Arc<TlsClientHello>>,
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
            scheme: http::uri::Scheme::HTTP,
            uri: part.uri,
            http_version: part.version,
            body: BufferStream::new(Limited::new(body, max_body_size)),
            extensions: part.extensions,
            headers: part.headers,
            client_socket_addr,
            local_socket_addr,
            routing_info: route,
            tls_client_hello: None,
        }
    }

    /// Cache the body in memory as it is read so it can be re-read (ASP.NET `Request.EnableBuffering`).
    ///
    /// Call [`seek_body`](Self::seek_body) with `0` to replay from the point where caching began.
    pub fn enable_buffering(&mut self) {
        self.body.enable_buffering();
    }

    /// Set the body read position (only after buffering). Use `0` to read again from the start.
    pub fn seek_body(&mut self, pos: usize) -> AspResult {
        self.body.seek(std::io::SeekFrom::Start(pos as u64))?;
        Ok(())
    }

    /// What the client offered in the TLS handshake of this connection. `None` for plain HTTP.
    /// Behind a proxy that terminates TLS over HTTPS, it describes the proxy.
    pub fn tls_client_hello(&self) -> Option<&TlsClientHello> {
        self.tls_client_hello.as_deref()
    }

    /// The matched endpoint
    pub fn get_endpoint(&self) -> Option<&crate::services::routing::Endpoint> {
        match &self.routing_info.route_info {
            crate::services::routing::RoutingResult::Found(route) => Some(route),
            _ => None,
        }
    }

    /// Returns the URI path used for route matching, excluding the query string.
    pub fn raw_path(&self) -> &str {
        self.uri.path()
    }

    /// Decodes valid UTF-8 escapes and resolves dot segments in absolute paths.
    /// Encoded slashes remain escaped, so `/a/../b%20c%2Fd` becomes `/b c%2Fd`.
    /// The asterisk request target maps to an empty string.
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
