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

## GraphQL

Enable the `graphql` Cargo feature and register an async-graphql schema with
`app.map_graphql("/graphql", schema)`. The endpoint accepts JSON POST requests
with a query or mutation, variables and an optional operation name.

Run the [example schema](examples/graphql.rs) with
`cargo run --example graphql --features graphql`, then POST the following
body to `/graphql` with `Content-Type: application/json`.

```json
{"query":"query Greet($name: String!) { hello(name: $name) }","variables":{"name":"Rust"}}
```

The example returns `{"data":{"hello":"Hello, Rust!"}}`.

With the `controller` and `graphql` features, a `#[post]` action can accept
`Body<async_graphql::Request>` and return `async_graphql::Response` directly.
Call `builder.add_controllers()` to register the route. The controller can
attach request-specific values with `request.into_inner().data(value)` before
executing the schema. Resolvers read those values through their GraphQL context.
The response uses JSON and carries headers set by resolvers.

Run `cargo run --features graphql --example graphql_controller` and send
`{"query":"{ path }"}` to `POST /graphql` as JSON. The
[controller example](examples/graphql_controller.rs) returns
`{"data":{"path":"/graphql"}}`.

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
