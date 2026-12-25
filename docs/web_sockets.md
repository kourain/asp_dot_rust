# WebSockets

Only `controller` is enabled by default. Enable `websocket` in `Cargo.toml` to accept WebSockets. The `full` feature also includes it.

```toml
[dependencies]
asp_dot_rust = { version = "0.3.3", features = ["websocket"] }
```

With the feature enabled, Hyper advertises extended CONNECT when it opens an HTTP/2 connection. A request becomes available to `ctx.web_sockets()` only when it reaches the registered WebSocket middleware and passes its handshake and origin checks. Middleware registered earlier can change the headers or end the request before those checks run.

Register WebSockets after building the application, then map an async handler to `/ws`. The same handler accepts HTTP/1.1 Upgrade and HTTP/2 extended CONNECT. Use `app.map` for it, because `map_get` does not receive the CONNECT request. A plain HTTP request to the endpoint receives HTTP 400.

```rust
app.use_web_sockets_with_options(WebSocketOptions {
    keep_alive_interval: Duration::from_secs(120),
    ..Default::default()
});
app.map("/ws", async |ctx| {
    let mut manager = ctx.web_sockets();
    if !manager.is_web_socket_request() {
        ctx.response.status_code = StatusCode::BAD_REQUEST;
        return;
    }
    match manager.accept_web_socket_async().await {
        Ok(socket) => {
            if let Err(error) = echo(socket).await {
                eprintln!("WebSocket echo failed: {error}");
            }
        }
        Err(_) => ctx.response.status_code = StatusCode::INTERNAL_SERVER_ERROR,
    }
});
```

From the repository root, run the [complete echo example](../examples/web_socket_echo.rs) with `cargo run --features websocket --example web_socket_echo`. The handler awaits the echo loop, which receives complete messages and sends them back with their original text or binary type. The transport reassembles fragmented messages and acknowledges a peer's Close with its status and description. Calling `HttpContext::abort()` or ending the request terminates an active socket.

A successful upgrade releases the server-wide request slot. The TCP connection still counts toward `max_socket_connections`. An HTTP/2 WebSocket also occupies a stream on its connection. See [server limits](./hyper_server.md).

## Options

```rust
use std::time::Duration;

builder.configuration.add_web_sockets(|options| {
    options.allowed_origins = vec!["https://chat.example.com".into()];
    options.keep_alive_interval = Duration::from_secs(30);
    options.keep_alive_timeout = Some(Duration::from_secs(10));
    options.close_timeout = Duration::from_secs(3);
    options.max_message_size = Some(1 << 20);
    options.max_frame_size = Some(1 << 20);
});

let mut app = builder.build();
app.use_web_sockets();
```

- **Origins.** The default list contains `"*"` and allows all origins. To restrict origins, replace the list as shown above. A valid handshake with an unlisted Origin receives HTTP 403. An empty list allows all origins, and clients may omit Origin. Apply authentication and authorization before accepting the socket.
- **Keep-alive.** By default, the server sends a Ping every two minutes and waits one second for a matching Pong. Setting `keep_alive_timeout` to `None` or zero selects unsolicited Pong frames. A zero interval disables heartbeats. Request timeouts apply until the handshake commits.
- **Slow readers.** When the receive queue fills, the server waits for the handler to consume a message. The heartbeat timer pauses during that wait because the server cannot read a Pong until space becomes available.
- **Subprotocols.** Read the client's offers with `ws.requested_protocols()`. Pass the selected token in `WebSocketAcceptContext { sub_protocol: Some("chat"), ..Default::default() }` to `accept_web_socket_with_context_async`. An invalid or unoffered selection returns an error before the response starts. The same context can override the keep-alive interval and timeout per connection.
- **Size limits.** `max_message_size` (default 64 MiB) and `max_frame_size` (default 16 MiB) limit incoming data, `None` removes the limit. A larger message ends the connection and `receive_async` returns an error.
- **Client-initiated close.** When the transport reads a Close frame, it replies with the same status and description, then signals `ctx.request_aborted` and starts the [cleanup deadline](./hyper_server.md#client-disconnects). The reply has a `close_timeout` deadline (one second by default). If the reply fails or times out, the handler still gets the signal.
- **Server-initiated close.** The client's acknowledgement lets `close_async` finish normally. If `close_timeout` expires first, the server drops the connection and `close_async` returns `Ok(())`.
- **Application shutdown.** A handler that waits for messages holds up the shutdown until its timeout. Watch [`ApplicationLifetime::stopping()`](./dependency_injection.md#stopping-the-application) beside `receive_async`, and call `close_async` when it is cancelled.
- **Compression.** WebSocket frames are uncompressed. The HTTP response compression middleware skips the committed handshake.
