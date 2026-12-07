# ASP.RS

Hard code a minimal framework, style base on ASP.NET (C#)

## Quick Start

### 1. Create a application

## MVC

### 1. Controller

Minimal Controller with routing, matched by a `matchit`-based radix tree
router with dynamic path parameters (`/{id}`) and per-method dispatch.

See [`docs/routing.md`](docs/routing.md) for the full guide, including path
parameters, query string parsing, and `404`/`405` resolution.

You can also register an async handler with `app.map`, wrap requests with `app.Use`, or accept a WebSocket connection. [Mapped handlers](docs/routing.md#mapping-a-handler-directly) · [Inline middleware](docs/middleware.md#register-an-inline-handler) · [WebSockets](docs/web_sockets.md)

### 2. Model

Not available yet

### 3. View

Not available yet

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

## Dependency Injection

ASP.RS includes a lightweight, `TypeId`-based dependency injection container inspired by ASP.NET Core's `IServiceCollection`.

Use `add_singleton`, `add_scoped`, and `add_transient` to register services. `Application::run()` validates declared constructor dependencies before serving requests.

See [`docs/dependency_injection.md`](docs/dependency_injection.md) for the full guide, including configuration injection, controller injection, and known limitations.

## License

Copyright (c) 2026 kourain.

The `asp_dot_rust` crate is licensed under the [Mozilla Public License 2.0](LICENSE).
The `asp_dot_rust_macros` crate is licensed under the [MIT License](asp_dot_rust_macros/LICENSE).
