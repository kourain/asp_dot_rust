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

## Cloudflare Workers

In a Rust Worker project targeting `wasm32-unknown-unknown`, add these dependencies (adjust the local path to your checkout):

```toml
[dependencies]
asp_dot_rust = { path = "../asp_dot_rust", default-features = false, features = ["cloudflare-worker"] }
serde = { version = "1", features = ["derive"] }
worker = "0.9"
```

Build the application on the first request and reuse it for the life of the isolate, so singletons are shared and `Env` configuration is read once:

```rust
use asp_dot_rust::{Application, ApplicationBuilder};
use std::{cell::OnceCell, rc::Rc};
use worker::{event, Context, Env, Request, Response, Result};

fn build(env: &Env) -> Application {
    let mut app = ApplicationBuilder::new();
    app.map("/hello/{name}", |_req, ctx| async move {
        Response::ok(format!("Hello, {}!", ctx.param("name").unwrap()))
    });
    app.build(env)
}

thread_local! {
    static APP: OnceCell<Rc<Application>> = const { OnceCell::new() };
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let app = APP.with(|app| app.get_or_init(|| Rc::new(build(&env))).clone());
    app.fetch(req, env).await
}
```

Run `npx wrangler dev` in the Worker project and visit `/hello/Rust`. Worker routes use the same matchit version and path normalization as native routes. Parameters are decoded after matching. Read platform bindings from `ctx.env`.

[`examples/cloudflare_worker`](examples/cloudflare_worker) is a complete Worker with `Env` configuration, a secret, singleton, scoped, transient and trait services, a controller and middleware. Run `npx wrangler dev` in that folder.

Implement `cloudflare_worker::Controller::register` to group actions and call `app.add_controller::<T>()` to register them. Each action uses `app.map_action(worker::Method::Get, path, handler)`. Explicit HEAD actions take priority over GET fallback. An unknown path returns 404 and an unsupported method returns 405.

Workers use the same [dependency injection](docs/dependency_injection.md) container as the native server. Register services with `app.services.add_singleton`, `add_scoped` or `add_transient`, and write constructors with `#[inject]` or `#[derive(DependencyInjectableService)]`. `build(env)` registers the `ConfigurationService` and checks the dependency graph. Each request gets its own scope in `ctx.services`.

Configuration comes from the Worker `Env`, not from TOML files. `app.configure::<T>("NAME")` reads the binding `NAME` once in `build` and deserializes it into `T`. The binding can be a `[vars]` entry in `wrangler.toml`, as text or a JSON object, or a secret. A missing binding, or one that does not fit `T`, leaves `T` without a value, so a `CfgRequire<T>` dependency fails the build check. Values can also be set in code with `app.configuration.insert` and `update`. Services must be `Send + Sync`, so platform bindings such as KV or D1 stay in `ctx.env`.

`inject_invoke` resolves `Serv<T>`, `Servs<T>`, `CfgOption<T>`, `CfgRequire<T>`, `CfgReload<T>`, or a tuple of them, before it calls the middleware. As on the native server, a missing service or a required configuration without a value panics. For example, with `GREETING = { text = "Hello" }` under `[vars]` in `wrangler.toml`:

```rust
use asp_dot_rust::{cloudflare_worker::{CfgRequire, Serv}, macros::inject};

#[derive(serde::Deserialize)]
struct GreetingOptions { text: String }

struct Greeting(String);

#[inject]
impl Greeting {
    fn new(options: CfgRequire<GreetingOptions>) -> Self {
        Self(options.text.clone())
    }
}

app.configure::<GreetingOptions>("GREETING");
app.services.add_scoped::<Greeting>();
app.inject_invoke(|req, ctx, greeting: Serv<Greeting>, next| async move {
    let mut response = next.run(req, ctx).await?;
    response.headers_mut().set("X-Greeting", &greeting.0)?;
    Ok(response)
});
```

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
