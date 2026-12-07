# ASP.RS

ASP.RS is a Rust web framework inspired by ASP.NET Core. It runs on Tokio and Hyper and supports async handlers, controllers, middleware and dependency injection.

## Quick Start

### 1. Create a project

Use a Rust 2024 project and add the framework and Tokio.

```sh
cargo new hello
cd hello
cargo add asp_dot_rust@0.3.5
cargo add tokio@1 --features macros,rt-multi-thread
```

### 2. Add two endpoints

Replace `src/main.rs` with the following code. The default `controller` feature enables the greeting action. The health check uses a mapped handler that accepts any HTTP method.

```rust
use asp_dot_rust::{
    ApplicationBuilder, api_controller, prelude::*,
    third_party::http::StatusCode,
};

api_controller!(pub HelloController {});

#[controller_route("hello")]
#[controller_inject]
impl HelloController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{name}")]
    pub async fn greet(&self, name: FromRoute<String>) -> impl ActionResult {
        results::ok(format!("Hello, {}!", *name))
    }
}

#[tokio::main]
async fn main() {
    let mut builder = ApplicationBuilder::new("hello");
    builder.add_controllers();
    let mut app = builder.build();

    app.map("/health", async |ctx| {
        ctx.response.status_code = StatusCode::OK;
        ctx.response.body = b"ok".to_vec();
    });

    app.run().await;
}
```

### 3. Configure and run

Create `appsettings.toml` next to `Cargo.toml`. This example limits the number of concurrent requests. Omitted settings keep their defaults.

```toml
[hyper_server]
max_concurrent_requests = 100
```

Run `cargo run` from the project directory. The default listener is `127.0.0.1:8080`. Try both endpoints in another terminal.

```sh
curl http://127.0.0.1:8080/health
# ok
curl http://127.0.0.1:8080/hello/Rust
# Hello, Rust!
```

Stop the server with Ctrl+C. To use another port, call `builder.with_http_port(3000)` before `builder.build()`.

## gRPC

Enable the optional `grpc` Cargo feature to mount an async handler on the same HTTP/2 listener as your HTTP routes. The handler receives an HTTP request with a streaming gRPC body and returns a result containing an HTTP response. Your handler handles method dispatch, gRPC message framing, payload encoding, and the final `grpc-status`.

```rust
app.map_grpc_service("helloworld.Greeter", handle_greeter_request);
```

Use the fully qualified service name from your protobuf definition. Clients can use cleartext HTTP/2 or TLS with the existing `https` feature and an HTTPS port. The `full` feature includes gRPC. Default builds omit it.

## Guides

- [Routing](docs/routing.md), [model binding](docs/model_binding.md) and [Swagger](docs/swagger.md)
- [Middleware](docs/middleware.md), [dependency injection](docs/dependency_injection.md) and [logging](docs/logging.md)
- [HTTP client](docs/http_client.md) for requests to other servers
- [Configuration and environment](docs/appsettings.md), [command-line arguments](docs/command_line_args.md) and [server limits and TLS](docs/hyper_server.md)
- [Streaming responses](docs/stream_response.md), [compression](docs/compression.md) and [WebSockets](docs/web_sockets.md)
- [Upgrading to 0.3.2](changelog.md#032-breaking-change) and [macro changes](asp_dot_rust_macros/changelog.md#031)

## License

Copyright (c) 2026 kourain.

The `asp_dot_rust` crate is licensed under the [Mozilla Public License 2.0](LICENSE).
The `asp_dot_rust_macros` crate is licensed under the [MIT License](asp_dot_rust_macros/LICENSE).
