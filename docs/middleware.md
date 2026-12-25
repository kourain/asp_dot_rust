# Middleware

A middleware is created once when the application runs and holds the next middleware (`next: MiddlewareNext`), like `RequestDelegate` in ASP.NET.

## Write a middleware

Register a middleware type with `app.use_middleware::<LogMiddleware>()`. The pipeline uses dependency injection to construct it at startup.

### Register an inline handler

Call `Use` on the application after `build()`. Use `next(ctx).await?` to pass an error to the caller. To end a request early, set the response and return before calling `next`.

```rust
app.Use(async |ctx, next| -> asp_dot_rust::AspResult {
    let started = std::time::Instant::now();
    next(ctx).await?;
    asp_dot_rust::logging::LOGGER::debug(format!("Request took {:?}", started.elapsed()));
    Ok(())
});
```

### Inject struct fields with `#[derive(DependencyInjectableMiddleware)]`

```rust
use asp_dot_rust::{
    http_context::HttpContext,
    macros::{DependencyInjectableMiddleware, middleware},
    AspResult, middleware::MiddlewareNext,
};

#[derive(DependencyInjectableMiddleware)]
pub struct LogMiddleware {
    next: MiddlewareNext,
}
#[middleware]
impl LogMiddleware {
    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        self.next.next_async(http_context).await
    }
}
```

### Inject constructor parameters with `fn new`

```rust
use asp_dot_rust::{AspResult, http_context::HttpContext, macros::middleware, middleware::MiddlewareNext};

pub struct LogMiddleware {
    next: MiddlewareNext,
}
#[middleware]
impl LogMiddleware {
    pub fn new(next: MiddlewareNext) -> Self {
        Self { next }
    }
    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        self.next.next_async(http_context).await
    }
}
```

## Request cancellation

Like [ASP.NET Core's HttpContext.RequestAborted](https://learn.microsoft.com/en-us/aspnet/core/fundamentals/use-http-context#requestaborted), `ctx.request_aborted` signals a client disconnect during an active request or a server abort. Clone the token before passing it to a long-running operation. Its type is `asp_dot_rust::http_context::CancellationToken`, re-exported from Tokio.

When the server detects a disconnect it signals the token immediately. The handler and middleware can continue asynchronous work for up to [`disconnect_timeout`](./hyper_server.md#client-disconnects) seconds (15 by default). They can await `ctx.request_aborted.cancelled()` to start cleanup. A handler that ignores the token can also finish within this period.

Sending the full response leaves the handler running. If the connection closes, the same deadline applies after HEAD, 304, fixed-length responses and `complete_async()`. Resetting one HTTP/2 stream only signals the affected request. After a [WebSocket upgrade](./web_sockets.md), the transport signals the token on a connection error or after replying to a client-initiated Close frame.

Call `ctx.abort()` to cancel the original token and terminate the request. Return immediately afterward. ASP.RS drops the pending pipeline when Tokio next polls it. Synchronous code runs until it yields or returns. Separately spawned tasks can listen with `token.cancelled().await`.

Before headers are sent, `ctx.abort()` closes the HTTP/1 connection or resets the affected HTTP/2 stream. After headers are sent, it aborts the active response or WebSocket. Stopping the listener cancels its outstanding pipelines. To send an ordinary HTTP error response, set the status and body and return without calling `next`.

Middleware can assign `ctx.request_aborted = ctx.request_aborted.child_token();` to give downstream operations a separate cancellation scope. The child inherits disconnects and aborts. Cancelling only the child leaves the HTTP pipeline running. See [request cancellation](./hyper_server.md#request-cancellation) for when the listener stops the pipeline after cancellation of the original token.

## Request scheme

`ctx.request.scheme` is `http` or `https`, depending on the listener that accepted the connection. Its type is `http::uri::Scheme`. The scheme that a client writes into the request line has no effect.

Behind a proxy that ends TLS, every request arrives as `http`. Let a middleware take the scheme from the proxy, and register it first. Clients can send the same header, so check that the request comes from the proxy.

```rust
use asp_dot_rust::{AspError, third_party::http::{HeaderValue, StatusCode, header, uri::Scheme}};

app.Use(async |ctx, next| {
    if ctx.request.client_socket_addr.ip().is_loopback()
        && let Some(scheme) = ctx.request.headers.get("X-Forwarded-Proto").and_then(|value| Scheme::try_from(value.as_bytes()).ok())
    {
        ctx.request.scheme = scheme;
    }
    next(ctx).await
});

app.Use(async |ctx, next| {
    if ctx.request.scheme == Scheme::HTTP {
        let target = ctx.request.uri.path_and_query().map_or("/", |target| target.as_str());
        let location = HeaderValue::from_str(&format!("https://www.example.com{target}")).map_err(AspError::new)?;
        ctx.response.status_code = StatusCode::PERMANENT_REDIRECT;
        ctx.response.headers.insert(header::LOCATION, location);
        return Ok(());
    }
    next(ctx).await
});
```

## Dependency injection

- `#[derive(DependencyInjectableMiddleware)]` fills one `MiddlewareNext` field and resolves fields typed `Serv<T>`, `CfgOption<T>`, `CfgRequire<T>`, and `CfgReload<T>` when the pipeline is built. Mark fields that use `Default::default()` with `#[di(default)]`.
- For custom construction, define `fn new` inside the `#[middleware]` impl. Its parameters can use the same dependency types and must include `MiddlewareNext`.
- Parameters of `invoke_async` after `http_context` are resolved on every request from the request scope, with the same types.

## What `#[middleware]` generates

`#[middleware]` implements `Middleware` using `invoke_async`. When the block contains `fn new`, it also implements `DependencyInjectableMiddleware` using that constructor. When the block contains only `invoke_async`, provide `DependencyInjectableMiddleware` via the derive or a manual implementation.

`DependencyInjectableMiddleware::inject` takes ownership of `MiddlewareNext` and passes it directly to the constructor or stores it in the derived field.

`invoke_async` can return `()` or a result whose error converts into `AspError`. The `Middleware` trait declares `inject_invoke_async` with return type `Result<(), AspError>`. An error that reaches the HTTP listener is logged and returns HTTP 500, or aborts a response whose headers have already been sent. If the headers are still pending, an error with a response from `with_error_response` sends that response instead and is not logged. [Logging](./logging.md#built-in-request-logging)

## Built-in middleware

Register middleware on the `Application` returned by `build()`. The first one registered is the outermost. The router runs at the end of the chain.

| Method on `Application` | Behavior | Configuration at pipeline startup |
| --- | --- | --- |
| `use_compression()` | Compresses eligible buffered responses after the inner middleware returns. | Optional `CompressionConfiguration`. [Compression](./compression.md) |
| `use_web_sockets()` | Lets mapped endpoints, middleware and controllers accept HTTP/1.1 and HTTP/2 WebSockets. | Enable `websocket`. Pass options directly with `use_web_sockets_with_options(options)`, or configure defaults with `builder.configuration.add_web_sockets(\|options\| { ... })`. [Echo endpoint example](./web_sockets.md) |
| `use_cors()` | Adds CORS headers for allowed origins and answers preflight requests with 204. A disallowed origin gets no CORS headers, and the request continues. | Register `CorsConfiguration`. An empty entry uses its default. [CORS with credentials](#cors-with-credentials) |
| `use_rate_limit()` | Counts requests per client socket IP and returns 429 when the limit is exceeded. | Requires a populated `RateLimitConfiguration`. A block can be shorter than the window: requests from before the block still count until `limit_seconds` have passed. |
| `use_request_timeout()` | Applies the [action timeout](./hyper_server.md#action-timeouts) to the middleware registered after it and the endpoint. On timeout it returns 408 or aborts a response that has already started. | Set `HyperConfig.action_timeout` or `#[action_timeout(seconds)]`. Zero disables the limit. |
| `use_static_files()` | GET serves a full file or one byte range. HEAD returns the full file headers without a body. Other methods continue down the pipeline. | Register `StaticFileConfiguration`. The configured directory must exist. |
| `use_authorize_basic()` | Parses Basic credentials into an `AuthUser` under `USER_CONTEXT_KEY`. The application is responsible for verifying the username and password. Missing or malformed credentials get 401 with a `WWW-Authenticate: Basic` challenge. | Enable `basic_auth`. |
| `use_authorize_bearer()` | Validates a bearer JWT using HS256 and the configured issuer and audience, then stores the user in the request context. | Enable `jwt_auth` and supply `JwtAuthConfiguration`. |
| `use_swagger()` | Serves the UI and generated API document. | Call `builder.add_swagger_gen()` before `build()` to register `OpenApiService`. [Swagger endpoints](./swagger.md#endpoints) |

Both authorization middlewares let requests without credentials reach [public endpoints](#public-endpoints).

### CORS with credentials

The default policy allows any origin and disables credentials. For credentialed requests, list each allowed origin explicitly. The middleware panics during pipeline construction if `allow_credentials` is true and `allowed_origins` contains `"*"`.

```rust
use asp_dot_rust::{ApplicationBuilder, configuration::CorsConfiguration};

let mut builder = ApplicationBuilder::new("Api");
builder.configuration.insert::<CorsConfiguration>(|cors| {
    cors.allow_origin("https://app.example.com").allow_credentials();
});
let mut app = builder.build();
app.use_cors();
```

`allow_origin()` replaces the default wildcard with the first explicit origin. Call it again for each additional origin. Calling `allow_any_origin()` restores the wildcard and disables credentials.

`allowed_headers` contains `"*"` by default. A preflight then gets back the headers it asks for, including `Authorization`. Browsers do not treat `"*"` in `exposed_headers` as a wildcard for credentialed requests, so name each header scripts need to read with `expose_header()`.

### Static file content types

The file extension selects `Content-Type`, ignoring case. An unknown extension is sent as `application/octet-stream`. A file without an extension is sent without a `Content-Type`.

### Static file ranges

A full GET returns 200. Files up to 64 KiB are buffered for response compression. Larger files stream in chunks of up to 64 KiB and bypass buffered compression. A satisfiable single byte range such as `Range: bytes=0-99` streams a 206 response with `Content-Range`. A range starting beyond the file returns 416. Malformed ranges and multiple ranges fall back to a full GET.

A client that continues a download sends `If-Range` with the `ETag` or `Last-Modified` of the part it has. It gets the range when the file is unchanged, and the full file otherwise.

### Static file caching

Each response carries an `ETag`, made from the modification time and the size of the file, and `Last-Modified`. As in ASP.NET Core, the middleware then answers conditional requests:

| Request | Response |
| --- | --- |
| `If-None-Match` with the current tag, or `If-Modified-Since` with the current date | 304 without a body |
| `If-Match` with another tag, or `If-Unmodified-Since` with an older date | 412 |

An entity tag takes precedence over a date. [Compressed responses](./compression.md#behavior) carry the weak form of the tag, which works for `If-None-Match`.

Without `Cache-Control`, a browser may use a file with `Last-Modified` for some time before it asks again. To make it ask every time, set `Cache-Control: no-cache` in a middleware registered before `use_static_files()`. Files whose name contains a version can use `max-age=31536000, immutable`.

### Static file paths

The middleware checks the [decoded path](./routing.md#request-paths) and serves only regular files whose canonical path is inside the configured directory. Unmatched requests continue down the pipeline.

Private names are not served and continue down the pipeline too:

- Files and folders whose name starts with a dot, such as `.env` or `.git`. The folder `/.well-known/` at the root of the directory is public.
- On Windows, files marked as hidden or system, alternate data streams such as `page.txt:note`, and names that end in a dot or a space.

### Bearer tokens

The token must carry `exp`, `iss` and `aud`, and the last two must match the configured issuer and audience. A token whose `nbf` is in the future is rejected. A 401 carries `WWW-Authenticate: Bearer`, with `error="invalid_token"` when a token was sent.

Always set `secret_key`. Building the pipeline panics when it is empty or still the public default, for example because `insert` leaves the field unset, or `update` runs for a section that the TOML files do not contain. Use a random key of at least 32 bytes.

### Public endpoints

`use_authorize_basic()` and `use_authorize_bearer()` check every request. The metadata `anonymous = true` lets requests without valid credentials reach an endpoint, for example a login or a health check:

```rust
app.use_authorize_bearer();
app.map_get("/health", health).with_metadata("anonymous", true);
```

On a controller, put `#[allow_anonymous]` on an action, or on the `impl` for all its actions:

```rust
#[post("/login")]
#[allow_anonymous]
async fn login(&self, login: Body<Login>) -> impl ActionResult { /* ... */ }
```

It is short for `#[attr(anonymous = true)]`. When it is on the `impl`, `#[attr(anonymous = false)]` makes a single action private again.

- Valid credentials still store the `AuthUser`. Without them, the endpoint runs and there is no user in the request context.
- The metadata counts only for the path and the HTTP method of the endpoint. A request that matches no endpoint needs credentials.
- Static files and Swagger answer before the endpoint does. When you register them after the authorization middleware, a public route such as `/{*path}` makes them public too.

## Limits

- A middleware is a singleton, take request scoped services in the parameters of `invoke_async`, not in `new`.
- Middlewares are created when the application runs, after all services are registered.
- Call `app.use_factory(|next| ...)` to construct middleware once when the pipeline is built.
- The macro `middleware!(pub Name, |ctx, next| -> AspResult { next.next_async(ctx).await })` defines a middleware with only the field `next`.
- Per request trace logging of each middleware was removed from the pipeline.
