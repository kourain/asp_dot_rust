use serde::Deserialize;

/// Upper bound of the default socket limit.
const MAX_DEFAULT_SOCKETS: usize = 65_536;

/// Socket limit derived from the soft file descriptor limit of the process.
#[cfg(unix)]
fn socket_limit_for(soft: u64) -> usize {
    // Leave descriptors for listeners, log files, database and outbound connections.
    // At most half is reserved, so a very low limit still accepts sockets.
    let reserved = (soft / 8).max(128).min(soft / 2);
    usize::try_from(soft - reserved).unwrap_or(usize::MAX).min(MAX_DEFAULT_SOCKETS)
}

#[cfg(unix)]
fn default_socket_limit() -> usize {
    rlimit::getrlimit(rlimit::Resource::NOFILE).map_or(MAX_DEFAULT_SOCKETS, |(soft, _)| socket_limit_for(soft))
}

#[cfg(not(unix))]
fn default_socket_limit() -> usize {
    MAX_DEFAULT_SOCKETS
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct HyperConfig {
    pub max_request_body_size: usize,
    pub max_request_headers_size: usize,

    /// Seconds to wait for HTTP/1 request headers. Zero disables the header timeout.
    pub header_read_timeout: u64,
    /// Total seconds spent waiting for incoming request body frames. Zero disables the limit.
    pub request_body_read_timeout: u64,
    /// Slowest average rate of a request body, in bytes per second of waiting. Zero disables the limit.
    /// It works with `request_body_read_timeout` or alone, when that limit is zero.
    pub min_request_body_data_rate: u64,
    /// Seconds of waiting before `min_request_body_data_rate` applies.
    pub min_request_body_data_rate_grace_period: u64,
    /// Seconds to let pending work finish after a client disconnect. Zero drops it immediately.
    pub disconnect_timeout: u64,
    /// Default seconds for a routed action, measured from dispatch. Zero disables the deadline.
    /// A controller or action can override this with `#[action_timeout(seconds)]`.
    pub action_timeout: u64,
    /// Seconds between HTTP/2 keep-alive PINGs. Zero disables keep-alive PINGs.
    pub http2_keep_alive_interval: u64,
    /// Seconds to wait for a PING acknowledgement. Zero also disables HTTP/2 keep-alive PINGs.
    pub http2_keep_alive_timeout: u64,

    /// Maximum open TCP sockets across all HTTP and HTTPS listeners. Read once at startup.
    pub max_socket_connections: usize,
    /// Maximum requests processed at the same time by the whole server. Read once at startup.
    pub max_concurrent_requests: usize,
    /// Maximum concurrent streams on one HTTP/2 connection.
    pub max_http2_requests_per_socket: u32,
    /// Seconds allowed for a TLS handshake or an idle connection before shutdown.
    /// A client that stops reading a response is disconnected after twice this time.
    /// Zero disables these timers.
    pub max_http_requests_per_socket_idle_timeout: u64,
}

impl Default for HyperConfig {
    fn default() -> Self {
        Self {
            max_request_body_size: 100 * 1024 * 1024, // 100 MB
            max_request_headers_size: 32 * 1024,      // 32 KB
            header_read_timeout: 10,
            request_body_read_timeout: 30,
            min_request_body_data_rate: 0,
            min_request_body_data_rate_grace_period: 5,
            disconnect_timeout: 15,
            action_timeout: 0,
            http2_keep_alive_interval: 20,
            http2_keep_alive_timeout: 10,
            max_socket_connections: default_socket_limit(),
            max_concurrent_requests: 1_000_000,
            max_http2_requests_per_socket: 20,
            max_http_requests_per_socket_idle_timeout: 30,
        }
    }
}
