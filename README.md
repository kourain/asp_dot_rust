# ASP.RS

Hard code a minimal framework, style base on ASP.NET (C#)

## Quick Start

### 1. Create a application

## Cloudflare Workers

In a Rust Worker project targeting `wasm32-unknown-unknown`, add these dependencies (adjust the local path to your checkout):

```toml
[dependencies]
asp_dot_rust = { path = "../asp_dot_rust", default-features = false, features = ["cloudflare-worker"] }
worker = "0.9"
```

Register async endpoints in the Worker fetch handler:

```rust
use asp_dot_rust::Application;
use worker::{event, Context, Env, Request, Response, Result};

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let mut app = Application::new();
    app.map("/hello/{name}", |_req, route| async move {
        Response::ok(format!("Hello, {}!", route.param("name").unwrap()))
    });
    app.fetch(req, env).await
}
```

Run `npx wrangler dev` in the Worker project and visit `/hello/Rust`. Worker routes use the same matchit version and path normalization as native routes. Parameters are decoded after matching. Read platform bindings from `route.env`.

Implement `cloudflare_worker::Controller::register` to group actions and call `app.add_controller::<T>()` to register them. Each action uses `app.map_action(worker::Method::Get, path, handler)`. Explicit HEAD actions take priority over GET fallback. An unknown path returns 404 and an unsupported method returns 405.

Register services through `app.services.add_scoped` or `add_transient`. Factories receive the request scope and can resolve dependencies. Register typed configuration with `add_config`, then resolve it as `CfgOption<T>` or `CfgRequire<T>`. Middleware receives dependencies at invocation and calls `next.run(req, ctx).await` to continue. For example:

```rust
use asp_dot_rust::cloudflare_worker::{CfgRequire, Serv};

struct Greeting(String);
app.services.add_config(String::from("Hello"));
app.services.add_scoped(|scope| {
    let text = scope.resolve::<CfgRequire<String>>()?;
    Ok(Greeting(text.to_string()))
});
app.inject_invoke(|req, ctx, greeting: Serv<Greeting>, next| async move {
    let mut response = next.run(req, ctx).await?;
    response.headers_mut().set("X-Greeting", &greeting.0.0)?;
    Ok(response)
});
```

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
