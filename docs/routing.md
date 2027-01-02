# Routing

ASP.RS matches incoming requests to controller actions using
[`matchit`](https://crates.io/crates/matchit), the same radix-tree router
used by `axum` and `hyper`'s own examples. `add_controllers()` invokes the registered controller callbacks and inserts their routes into the application builder's router. `Application::run()` installs the finished router before it builds the middleware pipeline.

## Core concepts

| Concept | Type | Purpose |
| ------- | ---- | ------- |
| Route collector | `RoutingServiceBuilder` | Each `ApplicationBuilder` has its own router. The process-wide `inventory` contains controller registration callbacks. |
| Compiled router | `RoutingService` | Registered as a singleton by `ApplicationBuilder::build()`. `Application::run()` stores the router prepared by `RoutingServiceBuilder` before initializing middleware. Read-only after startup. |
| Resolution result | `ResolvedRoute` | `http_context.request.routing_info` contains the match outcome in `route_info`, path parameters in `route_values` and query parameters in `query_values`. |
| Match outcome | `RoutingResult` | `Found(info)`, `NotFound`, or `MethodNotAllowed(allowed_methods)`. |

## Declaring routes on a controller

When upgrading to `asp_dot_rust` 0.3.2, check that `Cargo.lock` selects [`asp_dot_rust_macros` 0.3.1](../asp_dot_rust_macros/changelog.md#031) or a compatible newer release. If it still selects 0.3.0, run `cargo update -p asp_dot_rust_macros` before switching constructors to `HttpContext`.

Controller constructors receive an owned `HttpContext` handle. Existing
constructors can still use the deprecated `HttpContextRef` alias. When passing
the context to a helper, borrow it as `&HttpContext` for reads or
`&mut HttpContext` for mutation. The controller holds exclusive access until
its context drops. Middleware then regains access, including when a timeout
cancels the action or a panic unwinds the controller. See [controller ownership](./dependency_injection.md#injecting-into-a-controller).

```rust
use asp_dot_rust::{
    api_controller,
    controller::{ActionResult, FromRoute, get, post, results, route},
    http_context::HttpContext,
    macros::{controller_inject, controller_route},
};

api_controller!(pub HomeController {
    temp: String,
});

#[controller_route("home")] // root prefix; omit the argument (`#[controller_route]`) for no prefix
#[controller_inject]
impl HomeController {
    fn new(http_context: HttpContext) -> Self {
        Self { temp: Default::default(), http_context }
    }

    #[get("/")] // -> GET /home
    pub async fn index(&mut self) -> impl ActionResult {
        results::ok("Hello, World!")
    }

    #[get("/{id}")] // -> GET /home/{id}, a dynamic path parameter
    pub async fn show(&mut self, id: FromRoute<String>) -> impl ActionResult {
        results::ok(format!("home #{}", *id))
    }

    #[post("/update")] // -> POST /home/update
    pub fn update(&mut self) -> impl ActionResult {
        results::ok(self.temp.clone())
    }

    #[route(["get", "post"], "/health")] // multiple methods on the same path
    pub async fn health(&self) -> impl ActionResult {
        results::ok("ok")
    }
}
```

- The root prefix on `#[controller_route]` and the action's own route are
  joined with `/`, and surrounding slashes are trimmed, so
  `#[controller_route("/home/")]` + `#[get("/index/")]` and
  `#[controller_route("home")]` + `#[get("index")]` produce the same route.
- Path parameters use `matchit`'s `{name}` syntax (e.g. `/{id}`,
  `/{category}/{id}`). They are resolved per-request and exposed as
  `http_context.request.routing_info.route_values: HashMap<String, DecodableValue<String>>`.
  The values are percent-decoded after the route matched (an encoded `%2F` does not
  split a segment). A value that is not valid UTF-8 after decoding is stored with its raw text and `is_decoded = false`.
- An action may declare several route attributes, including different paths for the same HTTP method. Registering the same controller twice or repeating a path and method panics during registration.
- To conditionally register an action, put `#[cfg(...)]` and the route attribute directly on the method. A route attribute inside `#[cfg_attr(...)]` produces a compile error.
- A WebSocket controller action can use `#[route(["GET", "CONNECT"], "/ws")]` to handle both HTTP/1.1 Upgrade and HTTP/2 extended CONNECT. [WebSockets](web_sockets.md)
- A route attribute can be written by name (`#[get("/")]`) or with the full path of this crate (`#[asp_dot_rust::controller::get("/")]`). A name alone is always taken as the macro of this crate, so a `get` imported from another crate (`use other::get;`) is also taken as a route here. To use a macro of another crate with the same name, write its full path (`#[other::get("/")]`), a path that does not start at this crate is left to the other crate.

## Action cancellation

Declare an `asp_dot_rust::http_context::CancellationToken` parameter to receive a clone of the current `HttpContext.request_aborted` token. The controller macro supplies it directly, alongside any route or body parameters.

```rust
#[get("/report/{id}")]
async fn report(&mut self, id: FromRoute<u32>, token: CancellationToken) {
    let report = self.reports.generate(*id, token).await;
    self.http_context.response.status_code = http::StatusCode::OK;
    self.http_context.response.body = report;
}
```

ASP.RS signals the token when the client disconnects. The action can continue for [up to 15 seconds by default](./hyper_server.md#client-disconnects), even without a token parameter. Pass the token to services or separately spawned tasks that need to observe [request cancellation](./middleware.md#request-cancellation).

## Request paths

For `/v1/./old/../A%20B%2FC?x=1`, the request exposes three separate values.

| Method | Result |
| --- | --- |
| `request.raw_path()` | `/v1/./old/../A%20B%2FC` |
| `request.path()` | `/v1/A B%2FC` |
| `request.query_string()` | `x=1` |

Routing and CORS method lookups use the raw path with trailing slashes trimmed. Non-ASCII characters match their percent-encoded form, so a route declared as `/café` handles `/caf%C3%A9`. An escaped ASCII character does not match the plain one: `/%68ome` is not `/home`. `path()` returns a `Cow<'_, str>`. It decodes valid UTF-8 escapes, preserves `%2F` and `%2f` and resolves `.` and `..` segments on absolute paths, including encoded dots. For `OPTIONS *`, `raw_path()` returns `"*"` and `path()` returns `""`.

To protect a route in middleware, check the matched endpoint with `get_endpoint()`, for example a [route attribute](#route-attributes), instead of comparing `path()`. The route is selected by the raw path, which can differ from `path()`. Static files are looked up by `path()`.

After matching `/files/{name}` against `/files/A%2FB`, `request.route_values()["name"].value` is `"A/B"`. Check `is_decoded` before using a value manually, or use a [typed binder](./model_binding.md). `request.query_values()` exposes the parsed query parameters.

## Mapping a handler directly

After `build()`, call `app.map` to register an async handler for every HTTP method on a path. The handler writes to the response directly. Its path and query parameters are available in `ctx.request.routing_info`.

```rust
app.map("/health", async |ctx| {
    ctx.response.status_code = asp_dot_rust::third_party::http::StatusCode::OK;
    ctx.response.body = b"ok".to_vec();
});
```

A mapped handler and a controller action cannot share the same route pattern. Only controller actions contribute operations to the generated OpenAPI document.

## HTTP QUERY

Use `#[query("/search")]` or `#[route(["QUERY"], "/search")]` to register the `http::Method::QUERY` method. QUERY is safe and idempotent and describes the operation in its request body. Clients must send `Content-Type`. Use `Body<T>` to bind a JSON or XML query (or `FromBody<T>` for one field of it), or read the body in the action for a custom query format. [RFC 10008](https://www.rfc-editor.org/rfc/rfc10008.html#section-2)

Generated OpenAPI 3.2 documents describe QUERY with the `query` field on the Path Item Object. [OpenAPI 3.2 Path Item Object](https://spec.openapis.org/oas/v3.2.1.html#path-item-object)

## Action results

For actions that write their own [buffered or streamed response](stream_response.md), omit the return type or use `-> ()`. This works for both sync and async actions. The router leaves the status, headers and body intact. An empty action such as `pub fn index(&self) {}` sends **204 No Content** by default.

The status helpers in `asp_dot_rust::controller::results` return a `RouteResult<T>`. For example, `ok(model)` returns 200 and `created(model)` returns 201. Adding a `Location` with `.with_location(path)` returns `Result<RouteResult<T>, InvalidHeaderValue>`. Handle the header validation result before returning the action result.

Each status function also has a PascalCase alias. For example, `results::BadRequest("invalid id")` and `results::bad_request("invalid id")` call the same function.

Use `result.headers_mut().insert(...)` to set a response header. For headers with multiple values, such as `Set-Cookie`, call `result.headers_mut().append(...)` for each value. These headers replace values that middleware set earlier under the same name.

A `Content-Type` set this way applies to text only. `Raw`, `Json`, `Xml` and negotiated models always send their own. To send another type, such as `image/png`, set the header and the body on `http_context.response`.

```rust
use asp_dot_rust::controller::results::{self, RouteResult};
use serde::Serialize;

#[derive(Serialize)]
struct Message {
    text: &'static str,
}

fn look_up(found: bool) -> RouteResult<Message> {
    if found {
        results::ok(Message { text: "found" })
    } else {
        results::not_found(Message { text: "missing" })
    }
}
```

The router serializes the model according to the request's `Accept` header. It offers `application/json` and `application/xml`, honors weights and wildcards, ignores a `charset` parameter, and prefers JSON when both match equally or the header is absent. Browsers rank `application/xml` above `*/*`, so they receive XML, and a model that XML cannot represent, such as a map with numeric keys, returns 500. Wrap the model in `Json(model)` to always send JSON. XML uses a `response` root with a `value` field so sequences and scalars can also form XML documents. Negotiated responses include `Vary: Accept`. An unsupported selection returns 406 with an empty body.

Pass a `String` or `&str` directly for UTF-8 text. For example, `ok("default")` sends the seven bytes `default` with a default content type of `text/plain`. A model with `#[derive(Serialize)]` can be returned directly or in a collection. Vectors and slices, including `Vec<u8>`, use JSON/XML negotiation. Serde supports fixed arrays directly up to 32 elements. For longer arrays, use `ok(&array[..])` when the data outlives the result, or `ok(Vec::from(array))` to return owned data.

Use `ok(Raw(bytes))` to send a byte vector, byte array, byte slice or `Bytes` with `application/octet-stream`. Use `created(Json(model))` or `ok(Xml(model))` to fix the format for any serializable value. The wrapper becomes part of the return type, such as `RouteResult<Json<Item>>`. Use `Box<dyn ActionResult>` for branches with different body types.

Migrate a former `Ok(bytes)` call to `ok(Raw(bytes))` to preserve the response body. Use `no_content()` for 204 or `not_modified()` for 304. For a 302 with a known literal location, `redirect("/items").expect("valid redirect location")` produces the action result. Handle the possible header error for a dynamic location.

If the response has yet to start, the router applies the status from `status_code()` and the headers from `write_header` first. In `write_body_async(&self, request_headers: &HeaderMap, response: &mut HttpResponse)`, fill `response.body` to buffer bytes or call `response.write_async(chunk).await?` to stream each chunk.

An action can also return `asp_dot_rust::AspResult<impl ActionResult>` or `AspResult<Box<dyn ActionResult>>` to use `?`. The router writes the action result on `Ok`. An `Err(AspError)` propagates through middleware. If the response has yet to start, the HTTP listener writes the attached response and does not log the error. Without an attached response, it logs an unhandled error and sends HTTP 500 with an empty error header map and the body `Internal Server Error`. If the response has already started, the listener aborts the stream. An action returning `AspResult<()>` sends 204 No Content on success if it has yet to start the response.

A service can attach the status, headers and body to expose to the client. Its caller can pass the error along with `?`.

```rust
use asp_dot_rust::{AspError, AspResult, HttpErrorResponse, third_party::http::{HeaderValue, StatusCode, header}};

fn reject_reservation() -> AspResult {
    let body = br#"{"error":"queue_full"}"#.to_vec();
    let mut response = HttpErrorResponse::new(StatusCode::TOO_MANY_REQUESTS, body);
    response.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response.headers.insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
    Err(AspError::new("reservation queue at capacity").with_error_response(response))
}
```

```rust
use asp_dot_rust::controller::{ActionResult, results};

fn look_up(id: u32) -> Box<dyn ActionResult> {
    if id == 0 {
        return results::bad_request("id must be positive").into();
    }
    results::ok(format!("item {id}")).into()
}
```

### Error results

An action has two ways to turn an error into a response. Choose by whether middleware should see the error.

| Return type | Who writes the error result | Middleware sees an error |
| --- | --- | --- |
| `Result<T, E>` where `E: ActionResult` | The router, at once | No, `next_async` returns `Ok` |
| `AspResult<T>` with an `AspError` that carries a result | The HTTP listener, if no middleware handles the error | Yes, `next_async` returns `Err` |

#### Typed results

As with `Results<Ok<T>, NotFound>` in ASP.NET Core, an action can return `Result<T, E>` where `E` is itself an action result, such as `Result<impl ActionResult, impl ActionResult>` or `Result<impl ActionResult, RouteResult<Problem>>`. The router writes either side with content negotiation. The error is not logged. `Result<(), E>` sends 204 No Content on success. A `RouteResult` stores its status at run time, so one `RouteResult<Problem>` covers 400, 404 and 409. Implement `From<YourError> for RouteResult<Body>` so that `?` maps a domain error to a response.

```rust
use asp_dot_rust::prelude::*;

#[derive(serde::Serialize)]
struct Problem {
    error: &'static str,
}

struct Reserved;

impl From<Reserved> for RouteResult<Problem> {
    fn from(_: Reserved) -> Self {
        results::conflict(Problem { error: "reserved" })
    }
}

// Inside a controller impl.
#[get("/items/{id}")]
fn reserve(&self, id: FromRoute<u32>) -> Result<impl ActionResult, RouteResult<Problem>> {
    let id = self.repository.reserve(*id)?; // Result<u32, Reserved>
    Ok(results::created(format!("reserved {id}")))
}

#[get("/items/{id}/name")]
async fn name(&self, id: FromRoute<u32>) -> Result<impl ActionResult, impl ActionResult> {
    let Some(item) = self.repository.find(*id) else {
        return Err(results::not_found("item not found"));
    };
    Ok(results::ok(item))
}
```

#### Errors that carry a result

An `AspError` can carry an action result. `?` converts a `RouteResult` into such an error, and `AspError::from_result(result)` wraps any `ActionResult`. The error propagates through middleware like any other `AspError`, and `error.action_result()` returns the attached result, so middleware can log it, replace it or recover from it. If the error reaches the HTTP listener before the response has started, the listener writes the result with content negotiation instead of a 500 and does not log it as unhandled. `error.with_result(result)` attaches a result to an error that keeps its source. The result takes precedence over `with_response`. If the response has already started, the listener aborts the stream.

```rust
use asp_dot_rust::prelude::*;

#[derive(serde::Serialize)]
struct Problem {
    error: &'static str,
}

fn reserve(id: u32) -> AspResult<u32> {
    if id == 7 {
        return Err(AspError::from_result(results::conflict(Problem { error: "reserved" })));
    }
    Ok(id)
}

// Inside a controller impl.
#[get("/items/{id}")]
async fn find(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
    let item = self.repository.find(*id).ok_or_else(|| results::not_found("item not found"))?;
    let id = reserve(*id)?;
    Ok(results::ok(format!("{item} reserved as {id}")))
}
```

A middleware can return `Err(results::unauthorized("token required"))?` to answer 401 without a custom response.

## Path parameter conflicts are caught at startup

Two different controllers (or two actions) cannot register conflicting
dynamic segments on the same path, even under different HTTP methods —
for example `/{user_id}` and `/{id}` conflict regardless of the methods
each is registered under, because `matchit` cannot know which name to bind
at match time. Insertion into `matchit` fails in `add_controller_route`, so `add_controllers()` can panic with the conflicting route and insertion error. `RoutingServiceBuilder::build()` moves the populated router into `RoutingService`.

## Query string

`RoutingService::resolve` parses the request URI's query string into
`http_context.request.routing_info.query_values: HashMap<String, DecodableValue<String>>`:

- Keys and values are decoded as form data: `%XX` is decoded and `+` is a space
  (`%2B` is a plus).
- A flag-style parameter with no `=` (e.g. `?debug`) is kept with an empty
  string value (`"debug" -> ""`), it is not dropped.
- Duplicate keys: the last occurrence wins, whether it is valid or not, so
  `?id=1&id=2` gives `"2"`. The earlier values are discarded without an error.
- Empty pairs (`a=1&&b=2`) and pairs with an empty key (`=v`) are skipped.
- Invalid UTF-8 values retain the encoded text in `value` with `is_decoded = false` for binder errors (HTTP 422).
  A key with invalid UTF-8 cannot match a
  parameter name and is dropped.

## Resolving a request: `Found` / `NotFound` / `MethodNotAllowed`

Route lookup trims trailing slashes from the request path. For example, `/items`
and `/items///` reach the same action. The root path remains `/`.

HEAD selects an explicit HEAD action when one is registered, otherwise it uses
the GET action for the same path. The response sends the status and headers only.

`RoutingService::resolve(uri, method) -> ResolvedRoute` distinguishes two
failure cases instead of collapsing them into one:

- `RoutingResult::NotFound` — no route matches the path at all. The
  built-in `auto_route` middleware replies `404 Not Found`.
- `RoutingResult::MethodNotAllowed(Vec<http::Method>)` — the path matches a
  registered route, but not with this HTTP method. `auto_route` replies
  `405 Method Not Allowed` and lists the explicitly registered methods in
  the `Allow` header. HEAD appears only when the path has a registered HEAD action.
- `RoutingResult::Found(Arc<Endpoint>)` — the path and method both
  matched. The router invokes the controller action or mapped handler.

`RoutingService::get_allowed_methods(path)` returns an `Option<HashSet<http::Method>>`.
The CORS middleware uses this result to build `Access-Control-Allow-Methods`.

| Result | Route | Methods advertised by CORS |
| --- | --- | --- |
| `None` | No matching path | None |
| `Some(empty_set)` | An endpoint registered with `app.map` accepts any method | All methods allowed by the CORS policy |
| `Some(nonempty_set)` | The route has explicitly registered methods | Registered methods allowed by the CORS policy |

## Route attributes

`#[attr(key = value, ...)]` attaches `key = value` pairs to a route. The value is any expression of a type that is `Send + Sync + 'static` (a number, a bool, a `&'static str`). The getter clones the stored value, so reading it requires the exact type to implement `Clone`. For example, `5` is an `i32`, `5u8` a `u8`, `0.5` an `f64`, `0.5f32` an `f32`.

```rust
#[controller_route("files")]
#[attr(rate_limit = 100, zone = "files")] // below #[controller_route]: the default of every route of the controller
#[controller_inject]
impl FilesController {
    fn new(http_context: HttpContext) -> Self { Self { http_context } }

    #[get("/list")]               // rate_limit = 100 (i32), zone = "files"
    pub async fn list(&self) -> impl ActionResult { results::ok("list") }

    #[post("/upload")]
    #[attr(rate_limit = 5u8, audit = true)]   // rate_limit replaced (now a u8), audit added, zone kept
    pub async fn upload(&self) -> impl ActionResult { results::ok("upload") }
}
```

- Several `#[attr]` can be put on an impl or an action. A key can be set once on each of them, a second time is a compile error.
- An attribute on an action replaces the attribute with the same key of the impl, the value can be of another type. It applies to every route of the action.
- `#[attr]` on the impl has to be below `#[controller_route]`; above it, it is a compile error.
- Use `request.get_endpoint()` or `http_context.get_endpoint()` to access the matched route. Both return `None` for an unmatched request. Read a value with `endpoint.metadata.get::<u8>("rate_limit")`.
- `get::<T>` returns `None` when the key is missing or the value was stored as another type: a number is never converted (`5` is not found as a `u8`).
- `#[max_body_size(..)]` is a built-in attribute macro: `#[name(value)]` is `#[attr(name = value)]` with the value typed as the macro declares, and it needs no import of `attr`. They are all declared in `for_each_attr_alias!` in `asp_dot_rust_macros/src/controller/extra_attribute.rs`: a new one is one more entry there (`name: type`, or `name => key = value` for one without a value, with its doc comment) and nothing else. If you want it in `asp_dot_rust::controller`, add its name to the `pub use` of `src/controller/mod.rs`.
- The key `max_body_size` is the request body limit of the route, see below.
- `#[allow_anonymous]` is `#[attr(anonymous = true)]` and lets requests without credentials reach the route. [Public endpoints](./middleware.md#public-endpoints)

## Action timeout per route

Use `#[action_timeout(seconds)]` to set the [action deadline](./hyper_server.md#action-timeouts) for every route on an action. The deadline requires `app.use_request_timeout()`. An action overrides its controller's setting. A controller with no setting inherits `HyperConfig::action_timeout`, which defaults to `0` (disabled).

```rust
use asp_dot_rust::{api_controller, controller::{action_timeout, get}, http_context::HttpContext, macros::controller};

api_controller!(ReportsController {});

#[controller("reports")]
#[action_timeout(30)]
impl ReportsController {
    fn new(http_context: HttpContext) -> Self { Self { http_context } }

    #[get("/summary")]
    #[action_timeout(5)]
    async fn summary(&self) { /* up to 5 seconds */ }

    #[get("/list")]
    async fn list(&self) { /* inherits 30 seconds */ }

    #[get("/export")]
    #[action_timeout(0)]
    async fn export(&self) { /* no action deadline */ }
}
```

`#[action_timeout(5)]` stores the same metadata as `#[attr(action_timeout = 5u64)]`. Read it with `endpoint.metadata.get::<u64>("action_timeout")`. A missing key or a value of another type falls back to the server setting.

The [disconnect timeout](./hyper_server.md#client-disconnects) still applies when the action deadline is disabled.

## Request body limit per route

`max_request_body_size` of `HyperConfig` is the default limit. `#[max_body_size(bytes)]` gives a route its own limit, it is the same as `#[attr(max_body_size = bytes)]`, so it follows the rules of route attributes: on an action it applies to all its routes, below `#[controller_route]` it is the default of all the routes of the controller and an action can override it.

```rust
#[controller_route("files")]
#[max_body_size(1024 * 1024)]                     // default of the controller
#[controller_inject]
impl FilesController {
    fn new(http_context: HttpContext) -> Self { Self { http_context } }

    #[post("/note")]
    pub async fn note(&mut self) -> impl ActionResult { results::ok("note") } // 1 MiB

    #[post("/upload")]
    #[max_body_size(10 * 1024 * 1024)]            // this action: 10 MiB
    pub async fn upload(&mut self) -> impl ActionResult { results::ok("upload") }
}
```

- `#[max_body_size(5)]` reads `5` as a `usize`. For the long form, use `#[attr(max_body_size = 5usize)]`. Both the long form and `ActionRoute::with_attribute` preserve the value's type. If the value has another type, the listener uses `HyperConfig::max_request_body_size`.
- The listener selects the effective limit before constructing `HttpRequest` and passes it to the body stream. On a matched route, `endpoint.metadata.get::<usize>("max_body_size")` exposes an explicit override. The effective limit is not stored as a public request field.
- The listener rejects a declared `Content-Length` over the limit with HTTP 413 before middleware runs. If a [body binder](./model_binding.md#errors) detects the excess while reading a chunked upload, it also returns 413.
- When reading `request.body` directly, handle the read error yourself. The underlying error is `http_body_util::LengthLimitError`. With [buffering](./model_binding.md#body-buffering-multiple-reads) enabled, follow `Error::source()` to inspect it.
- An unknown path or method uses the default limit.

## Known limitations

- No route groups/areas beyond a single controller-level prefix.

See [model binding](./model_binding.md) for `FromRoute`, `FromQuery` and `FromBody`.
