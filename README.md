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

## Dependency Injection

ASP.RS includes a lightweight, `TypeId`-based dependency injection container inspired by ASP.NET Core's `IServiceCollection`.

Use `add_singleton`, `add_scoped`, and `add_transient` to register services. `Application::run()` validates declared constructor dependencies before serving requests.

See [`docs/dependency_injection.md`](docs/dependency_injection.md) for the full guide, including configuration injection, controller injection, and known limitations.

## License

Copyright (c) 2026 kourain.

The `asp_dot_rust` crate is licensed under the [Mozilla Public License 2.0](LICENSE).
The `asp_dot_rust_macros` crate is licensed under the [MIT License](asp_dot_rust_macros/LICENSE).
