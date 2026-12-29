# HyperConfig (HTTP server tuning)

`HyperConfig` controls request limits and connection timers for every HTTP listener. The application reads `max_socket_connections` and `max_concurrent_requests` once at startup. All other settings reload for new connections. Requests on an existing connection keep that connection's snapshot.

| Field | Type and default | Effect |
| ----- | ---------------- | ------ |
| `header_read_timeout` | `u64`, 10 seconds | Time allowed to read HTTP/1 request headers. Zero disables the header timeout. |
| `request_body_read_timeout` | `u64`, 30 seconds | Total time allowed to wait for HTTP/1 and HTTP/2 request body data. Zero disables this limit. [Upload timeouts](#upload-timeouts) |
| `min_request_body_data_rate` | `u64`, 0 | Slowest average rate of a request body, in bytes per second. Zero disables this limit. [Upload timeouts](#upload-timeouts) |
| `min_request_body_data_rate_grace_period` | `u64`, 5 seconds | Time to wait for body data before the rate applies. |
| `disconnect_timeout` | `u64`, 15 seconds | Time for pending work to finish after a [client disconnect](#client-disconnects). Zero stops it immediately. |
| `action_timeout` | `u64`, 0 (disabled) | Default time allowed for controller actions and `app.map` handlers when [`use_request_timeout()`](#action-timeouts) is registered. A controller or action can override it with [`#[action_timeout(seconds)]`](./routing.md#action-timeout-per-route). |
| `http2_keep_alive_interval` | `u64`, 20 seconds | Interval between HTTP/2 keep-alive PINGs. Zero disables keep-alive PINGs. |
| `http2_keep_alive_timeout` | `u64`, 10 seconds | Time to wait for a PING acknowledgement. Zero also disables keep-alive PINGs. |
| `max_request_body_size` | `usize`, 100 MiB | Default request body limit. A matched route can override it with `#[max_body_size(...)]`. |
| `max_request_headers_size` | `usize`, 32 KiB | Caps parsed request headers. HTTP/2 also receives this value as its maximum header list size, capped at `u32::MAX`. |
| `max_socket_connections` | `usize`, derived from `ulimit -n` | Total open sockets across HTTP and HTTPS listeners, including TLS handshakes, idle sockets and upgraded WebSockets. The server closes excess sockets immediately. Zero refuses every socket. Values above Tokio's `Semaphore::MAX_PERMITS` are capped at that maximum. [Default value](#default-socket-limit) |
| `max_concurrent_requests` | `usize`, 1,000,000 | Requests processed at the same time across all HTTP and HTTPS listeners, counted until middleware and the response body finish, including cleanup after disconnect. An accepted WebSocket upgrade gives its slot back. Excess requests get **503** immediately without queuing and without running middleware. Zero refuses every request. Values above Tokio's `Semaphore::MAX_PERMITS` are capped at that maximum. |
| `max_http2_requests_per_socket` | `u32`, 20 | Maximum concurrent HTTP/2 streams per socket. Completing a stream frees capacity. |
| `max_http_requests_per_socket_idle_timeout` | `u64`, 30 seconds | Maximum TLS handshake time and maximum time without active HTTP requests. A client that stops reading a response is disconnected after twice this time. Zero disables these timers. HTTP/2 PINGs do not restart the idle timer. |

## Default socket limit

On Unix, the server reserves one eighth of the soft file descriptor limit, with a minimum reserve of 128 and a maximum of half the limit. The remaining socket capacity is capped at 65,536. A soft limit of 1,024 gives 896 sockets. The default is 65,536 on other platforms or if reading the limit fails.

An explicit `max_socket_connections` replaces this calculation. The server warns if it exceeds the known Unix soft limit and leaves the OS limit unchanged. Both server-wide limits are still capped at `Semaphore::MAX_PERMITS`.

## Connection and request handling

After `accept()` fails with `ConnectionAborted`, `ConnectionReset` or `BrokenPipe`, the listener retries immediately. Other errors, including file descriptor exhaustion, trigger a 100 ms delay before retrying.

The connection idle timer runs independently of the HTTP/1 header timeout and HTTP/2 keep-alive PINGs. When the idle timer expires, Hyper begins graceful shutdown: it accepts no new requests, and responses in flight can finish.

A connection is busy while the application works on a request, including a stream that has nothing to send yet. A response that only waits for its client to read does not count. If the client takes no data for twice the idle timeout, 60 seconds by default, the server closes the connection, which counts as a [client disconnect](#client-disconnects). Each time the client takes more data, the timer restarts, so a slow download can finish. The operating system reports this in steps, on Windows of up to 256 KB, so with the default timeout a client has to read at least 5 KB per second. Other active streams keep an HTTP/2 connection open, even when one of its downloads is paused.

Before the middleware pipeline runs, ASP.RS checks the request headers, counting the name length, value length and four bytes of overhead per field. An excess returns **431**. A declared `Content-Length` above the effective body limit returns **413**. The incoming body stream also enforces the limit while it is read. [Per-route body limits](./routing.md#request-body-limit-per-route)

An HTTP/1.x response can be complete before the client has sent the whole request body, for example a 413. The server then closes the connection, but first discards what the client still sends, for up to 5 seconds, so that the client can read the response. The socket counts toward `max_socket_connections` until then.

## Upload timeouts

The listener enforces `request_body_read_timeout` for every request. All reads of the same request share the limit, including body and form binders. Each wait for a new frame counts, even if the handler cancels the read and retries. Receiving a chunk does not restart the timer. Time spent processing chunks or replaying buffered bytes is excluded.

A timed-out read fails with `io::ErrorKind::TimedOut`. When the pipeline returns, the server sends **408 Request Timeout** and closes HTTP/1.x connections with an incomplete body. HTTP/2 keeps the connection available for other streams. If the response has already started, the server aborts the response stream. Handlers reading the body directly should return on read errors.

The total time is one of two limits. Use either, both or neither:

| Limit | Settings | A request ends with 408 when |
| --- | --- | --- |
| Total time | `request_body_read_timeout` | the server has waited longer than this, however much data has arrived |
| Rate | `min_request_body_data_rate`, `min_request_body_data_rate_grace_period` | the data has arrived more slowly on average than this, after the grace period |

By default only the total time applies. To accept large uploads over slow connections, turn it off and require a rate, for example the one of Kestrel:

```toml
[hyper_server]
request_body_read_timeout = 0
min_request_body_data_rate = 240
min_request_body_data_rate_grace_period = 5
```

The rate counts the same waiting time as the total. Body binding also counts toward the action timeout.

## Request cancellation

Cancellation is cooperative across the entire HTTP request pipeline, including middleware, controller actions and `app.map` handlers. Calling `cancel()` on the original `ctx.request_aborted` token or a clone signals cancellation immediately. Code already running can continue until the pipeline returns or yields control to the listener. An `.await` on a ready future continues in the same poll.

For example, if middleware calls `ctx.request_aborted.cancel()` and then `next(ctx).await`, the endpoint can still run in that poll. **This is expected behavior.** The listener can discard the buffered response even if the endpoint has already performed side effects. Cancellation cannot undo that work.

To stop the request before dispatch, call `ctx.abort()` and return without calling `next`. To test cancellation of pending work, first let the handler yield on a pending future, then cancel the original token from another task and verify that the listener drops the handler. [Request cancellation tests](../tests/request_cancellation.rs)

The listener applies separate rules for [client disconnects](#client-disconnects) and [action timeouts](#action-timeouts). Cancelling a [replacement child token](./middleware.md#request-cancellation) only signals operations using that child or its descendants.

## Application shutdown

When the application begins to stop, the listener signals `ctx.request_aborted` and leaves the pipeline running. The request can finish its work and send its response until the [shutdown timeout](./dependency_injection.md#stopping-the-application) is over. A client disconnect still starts the cleanup deadline below. To end a request at that time, call `ctx.abort()`: cancelling the token again has no effect.

## Client disconnects

When the listener detects a disconnect, it signals [`ctx.request_aborted`](./middleware.md#request-cancellation) immediately. The handler and middleware can finish outstanding work for up to `disconnect_timeout` seconds. For example, a handler that has already run for 20 seconds still has 15 seconds by default. The listener drops unfinished work at the deadline and skips sending the response. Setting the limit to zero stops the pipeline on disconnect.

An explicit `ctx.abort()` or the end of the [shutdown timeout](./dependency_injection.md#stopping-the-application) stops the pipeline even during cleanup. An earlier action or middleware deadline still applies.

## Action timeouts

Call `app.use_request_timeout()` to enable the deadline. Without it, `action_timeout` and `#[action_timeout]` have no effect. The middleware uses the [route timeout](./routing.md#action-timeout-per-route) when present and otherwise falls back to `HyperConfig::action_timeout`. Zero disables the deadline, including when a route explicitly overrides a positive server default.

A positive timeout starts when the request reaches `RequestTimeoutMiddleware`. It covers the middleware registered after `use_request_timeout()` and the endpoint, including controller activation, binding, the handler and writing its action result. Register it last to limit only the endpoint. Sending headers, calling `complete_async()` or disconnecting does not restart the timer. An accepted WebSocket upgrade ends the HTTP deadline.

At the deadline the middleware drops the pending pipeline and signals the original request token. It sends **408 Request Timeout** if headers are still pending, or aborts an active stream. A completed response keeps its original status. Tokio can only interrupt asynchronous work when it yields. Blocking code and separately spawned tasks need their own cancellation handling.

In Rust, `HyperLimit` is an alias for `HyperConfig`. Both names configure the same `[hyper_server]` entry.

## Configure the listener

The built-in `hyper_server` entry reads `appsettings.toml` in the working directory. Every field is optional.

```toml
[hyper_server]
max_socket_connections = 512
max_concurrent_requests = 256
max_http2_requests_per_socket = 16
max_http_requests_per_socket_idle_timeout = 45
request_body_read_timeout = 60
action_timeout = 0
disconnect_timeout = 15
```

Restart the server to change the first two limits. The stream limit and the idle, body read, disconnect and action timeouts apply to new connections after reload. Each valid section starts from `HyperConfig::default()` and replaces the previous section. An empty `[hyper_server]` resets all fields to defaults. A missing section leaves the current settings in place.

Use `update::<HyperConfig>()` for overrides that should apply after each successful load or reload.

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::HyperConfig};

let mut builder = ApplicationBuilder::new("MyApp");
builder.configuration.update::<HyperConfig>(|cfg| {
    cfg.header_read_timeout = 5;
    cfg.disconnect_timeout = 15;
    cfg.max_request_body_size = 8 * 1024 * 1024;
});
```

To read only `server.toml`, replace the binding **before** registering any overrides. Rebinding replaces earlier callbacks. A plain `configure::<HyperConfig>("hyper_server")` accepts the section from every registered file and starts without a value. See [TOML configuration](./appsettings.md).

```rust
use asp_dot_rust::{
    ApplicationBuilder, configuration::HyperConfig,
    services::configuration::CfgEntryAllowReloadFile,
};

let mut builder = ApplicationBuilder::new("MyApp");
let path = std::path::absolute("server.toml").unwrap();
builder.configuration
    .add_toml_file(&path, true)
    .configure_default_entry::<HyperConfig>(
        "hyper_server",
        CfgEntryAllowReloadFile::AllowedFullPaths(vec![path]),
    );
```

## HTTPS / TLS

Enable the `https` or `full` Cargo feature. Register both ports to serve HTTP and HTTPS side by side with shared `HyperConfig` limits.

```rust
use asp_dot_rust::ApplicationBuilder;

let mut builder = ApplicationBuilder::new("MyApp");

builder
    .with_http_port(8080)
    .with_https_port(8443, "certs/fullchain.pem", "certs/privkey.pem");
```

- `cert_path` must be a PEM-encoded certificate chain: the leaf certificate first, followed by any intermediate certificates.
- `key_path` must be a PEM-encoded private key: PKCS#8, PKCS#1 (RSA), or SEC1 (EC).
- Only **one** certificate/key pair is supported per application. Calling `with_https_port` more than once with different paths overwrites the previously loaded TLS configuration — every registered HTTPS port shares the same certificate (SNI/multi-cert is not supported).
- Client certificate authentication (mTLS) is not supported; the server never requests a client certificate.
- `with_https_port()` reads both files immediately and panics if either file is unreadable or malformed.
- HTTPS advertises `h2` and `http/1.1` via ALPN. For cleartext HTTP/2, use a client that sends the HTTP/2 connection preface directly.

### Command line

When the application loads process arguments with `StartupArgsConfiguration::with_args()`, the builder reads the HTTPS port and certificate paths during `build()`. See [Command-line arguments](./command_line_args.md).

```bash
my_app --https-port 8443 --tls-cert certs/fullchain.pem --tls-key certs/privkey.pem
```

`--https-port` is ignored (with a warning logged) if either `--tls-cert` or `--tls-key` is missing — HTTPS is only enabled when all three are present.

Each value can also come from an environment variable: `ASP_RS_HTTPS_PORT`, `ASP_RS_TLS_CERT` and `ASP_RS_TLS_KEY`, or the same names with the `ASP_DOT_RUST_` prefix. A flag overrides its variable, and `with_https_port()` in code overrides both. See [Web application configuration](./appsettings.md#web-application-configuration).

```bash
ASP_RS_TLS_CERT=certs/fullchain.pem ASP_RS_TLS_KEY=certs/privkey.pem my_app --https-port 8443
```
