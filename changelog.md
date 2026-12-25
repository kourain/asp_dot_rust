# Change log

## 0.4.0

### 0.4.0 New

- The application stops in order on Ctrl+C, SIGTERM, or `ApplicationLifetime::stop()`. The listeners close, running requests finish, and then the background services end. `HostBuilder.shutdown_timeout` limits this to 30 seconds by default. [Stopping the application](docs/dependency_injection.md#stopping-the-application)
- `ApplicationLifetime::stopping()` returns a `CancellationToken` that tells event streams and WebSockets to end. Inject it with `Serv<ApplicationLifetime>`.
- A `BackGroundService` can implement `invoke_with_token_async(&mut self, stopping: CancellationToken)` to finish its work when the application stops. One that implements `invoke_async(&mut self)` needs no change and ends at its next `.await`. [Hosted services](docs/dependency_injection.md#hosted-services)
- `ctx.request.scheme` tells whether a request came over HTTP or HTTPS. Middleware behind a proxy can replace it. [Request scheme](docs/middleware.md#request-scheme)
- `use_static_files()` sends `ETag` and `Last-Modified`, and answers 304 when the client has the current file. It also supports `If-Match`, `If-Unmodified-Since` and `If-Range`. [Static file caching](docs/middleware.md#static-file-caching)
- Environment variables such as `ASP_RS_MAIL__SMTP__PORT` and startup arguments such as `--mail.smtp.port` supply values for any bound configuration entry. The order is variables, TOML files, arguments, code, and the later source wins. [Configuration sources](docs/appsettings.md#configuration-sources)
- `configure::<T>("mail.smtp")` binds a nested table.
- `HyperConfig.min_request_body_data_rate` ends uploads that are slower than a number of bytes per second. It works beside `request_body_read_timeout` or replaces it, and is off by default. [Upload timeouts](docs/hyper_server.md#upload-timeouts)
- An application can create the response to invalid parameters itself, with all invalid fields at once, for example `{"code":"INVALID","errors":{"age":["is not plausible"]}}`. Register an `InvalidModelStateResponseFactory`, as in ASP.NET Core. Without one, the response is the text of the first error as before. [Your own error response](docs/model_binding.md#your-own-error-response)
- `BindError` names the field of a JSON, XML or form body that does not fit its type, such as `address.zip` or `items[1].price`.
- `Validate::validate` can report several errors with `ModelState`. [DTO validation](docs/model_binding.md#dto-validation)
- `app.map_get()`, `map_post()`, `map_put()`, `map_patch()`, `map_delete()` and `map_methods()` register a handler for certain HTTP methods. They can share a path with each other and with controller actions. [Endpoints for one HTTP method](docs/routing.md#endpoints-for-one-http-method)
- `with_metadata(key, value)` after `app.map()` or `map_get()` attaches a value that middleware can read, like `#[attr]` on a controller action. The keys `max_body_size` and `action_timeout` set the limits of the endpoint.
- `use_authorize_basic()` and `use_authorize_bearer()` let requests without valid credentials reach an endpoint with the metadata `anonymous = true`, such as `app.map_get("/health", health).with_metadata("anonymous", true)`. On a controller or one of its actions, write `#[allow_anonymous]`. [Public endpoints](docs/middleware.md#public-endpoints)

### 0.4.0 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `get_service::<T>()` returned `Serv<T>` and panicked when `T` was not registered | It returns `Option<Serv<T>>` | Rename the call to `get_required_service::<T>()` to keep the old behavior. The names now match ASP.NET Core. [Looking up a service](docs/dependency_injection.md#looking-up-a-service) |
| `get_keyed_service::<T>(key)` returned `Serv<T>` | It returns `Option<Serv<T>>` | Rename the call to `get_required_keyed_service::<T>(key)`. |
| `configure::<T>("a.b")` bound the TOML key `"a.b"` | It binds the key `b` of the table `a` | Rename a key that contains a dot. |
| `BindError::Deserialize(message)` | `BindError::Deserialize { name, field, message }` | Affects only code that builds or matches this variant. |
| `ValidationError { field, message }` could be written as a literal | Use `ValidationError::new(field, message)` | The error can now contain further errors. |
| `RoutingError` had three variants | It also has `InvalidModel(ModelState)` | Add an arm where you match all variants. |
| `app.map()` returned `&mut Application` | It returns a `RouteHandlerBuilder` | Chains such as `app.map(..).map(..)` still work. Affects only code that stores or returns the result. |

### 0.4.0 Change

| Old | New | Note |
| --- | --- | --- |
| Ctrl+C ended the process at once, and `Application::run()` never returned | `run()` returns when the application has stopped, and the code after it runs | A second Ctrl+C skips the wait for requests and services. |
| `HostBuilder` had one field | It also has `shutdown_timeout` | Affects only code that builds the struct with all its fields. |
| Browsers asked for a static file each time | They may use a cached file for some time, because it has `Last-Modified` | Set `Cache-Control: no-cache` to make them ask. [Static file caching](docs/middleware.md#static-file-caching) |
| `use_compression()` removed a strong `ETag` | It becomes a weak one, such as `W/"1"` | Clients can reuse a compressed response after a 304. |
| `use_authorize_basic()` and `use_authorize_bearer()` ignored a route attribute named `anonymous` | `#[attr(anonymous = true)]` makes the route public | Rename the attribute if your application uses it for something else. |

### 0.4.0 Fix

- Several HTTP methods can share a path that has text on both sides of a parameter, such as `/report-{id}.pdf`. Startup could panic with a conflict between routes that did not conflict.

## 0.3.4

### 0.3.4 Fix

- Routing resolves `.` and `..` segments, including encoded dots, before it matches a route, as Kestrel does. It used to match the path as sent, so a request could reach a route that a check of `request.path()` in middleware did not see. [Request paths](docs/routing.md#request-paths)
- `use_rate_limit()` keeps counting the requests from before a block. With `block_duration_seconds` shorter than `limit_seconds`, each block used to give the client a new quota.
- `use_authorize_bearer()` refuses the public default `secret_key` and an empty one at startup. Anyone could sign a token for a server that ran with them.
- Errors in a TOML file are logged with the file and the line or key, but without the configured value, which can be a secret. [Missing files and sections](docs/appsettings.md#missing-files-and-sections)
- `use_static_files()` no longer serves files and folders whose name starts with a dot, such as `.env` or `.git`. `/.well-known/` stays public. On Windows it also skips hidden and system files, alternate data streams, and names that end in a dot or a space. [Static file paths](docs/middleware.md#static-file-paths)
- A client that stops reading a response is disconnected after twice `max_http_requests_per_socket_idle_timeout`, by default 60 seconds. It used to keep its request slot and the buffered response for as long as it liked. A slow client that keeps reading is no longer cut off at the end of a response. [Connection handling](docs/hyper_server.md#connection-and-request-handling)
- Models are sent as JSON to a client that accepts `*/*`, as in ASP.NET Core. Browsers rank `application/xml` above `*/*`, so they used to get XML, or a 500 for a model that XML cannot represent. [Action results](docs/routing.md#action-results)
- An action result that fails to serialize logs an error. It returned 500 without a trace in release builds.
- `Raw`, `Json`, `Xml` and models keep a `Content-Type` that the action sets, such as `image/png` or `application/problem+json`. They used to replace it. [Action results](docs/routing.md#action-results)
- `Set-Cookie` and `Vary` headers of an action result or an error response are added to the ones that middleware has set. They used to replace them, so a session cookie could get lost.
- `Body` and `FromBody` read `application/*+json` and `application/*+xml` bodies, such as `application/cloudevents+json`. They used to answer 422.
- The 400, 401, 404, 405, 429 and unhandled 500 responses of the framework have the `Content-Type` `text/plain; charset=utf-8`. Browsers had to guess the type. Binding errors now name the charset too.
- An HTTP/1.1 request with a missing, repeated or invalid `Host` header gets 400, as RFC 9112 requires. [Connection handling](docs/hyper_server.md#connection-and-request-handling)
- `#[derive(DependencyInjectableService)]` accepts generic structs, such as `Repository<T>`. It used to fail to compile. Needs `asp_dot_rust_macros` 0.3.3. [Generic services](docs/dependency_injection.md#generic-services)
- A CORS preflight for a path without a route lists the methods of the policy. The list was empty, so browsers blocked requests that static files or other middleware answer. [Resolving a request](docs/routing.md#resolving-a-request-found--notfound--methodnotallowed)
- A client that still uploads can read an early response, such as 413 or 401. The server closed the connection at once, which often destroyed the response on its way. [Connection handling](docs/hyper_server.md#connection-and-request-handling)
- Entries logged just before the process ends are written to the console, also when startup panics. They could get lost, for example the reason why a configuration file was skipped. [Logging](docs/logging.md#known-limitations)
- Connections that a client breaks are logged at the Debug level with the client address, and a missing default `appsettings.toml` as information. Both used to be errors. [Logging](docs/logging.md#built-in-request-logging)
- `use_compression()` uses brotli level 5 instead of 11 by default. 64 KB of JSON take about 2 ms instead of 100 ms and get about 18% larger. PDF, WOFF, Office and archive files are no longer compressed again. [Compression](docs/compression.md)

### 0.3.4 Change

| Old | New | Note |
| --- | --- | --- |
| `use_authorize_bearer()` started with the default `JwtAuthConfiguration` | Startup fails | Set `secret_key` in code or in a TOML file. |
| `use_static_files()` served dot files, and hidden files on Windows | They continue down the pipeline, which usually ends in a 404 | Rename a file that must be public, or serve it from an endpoint. |
| A paused download stayed open | It is closed after 60 seconds by default | Clients can resume with a `Range` request. Raise the idle timeout, or set it to `0` to disable the limit. |
| `Accept: application/xml, */*;q=0.1` selected XML | It selects JSON | Leave out `*/*` to get XML. |
| `Raw`, `Json` and `Xml` always sent their own `Content-Type` | A type set earlier in the pipeline is kept | Remove a `Content-Type` that middleware sets before the action when it does not describe the result. |
| Framework errors such as 404 had no `Content-Type` | They are `text/plain; charset=utf-8` | Middleware that replaces the body of such a response must also set its type. |
| HTTP/1.1 requests without a `Host` header were served | They get 400 | Hand-written clients and health probes must send `Host`, or use HTTP/1.0. |

## 0.3.3

### 0.3.3 Fix

- `use_authorize_bearer()` rejects a JWT without `iss` or `aud`. Such a token used to skip the issuer and audience checks. A token whose `nbf` is in the future is rejected too.
- A 401 from `use_authorize_basic()` or `use_authorize_bearer()` carries the `WWW-Authenticate` challenge required by RFC 9110, so browsers show the Basic login prompt.
- With `"*"` in `allowed_headers`, `use_cors()` answers a preflight with the headers it requests. Browsers reject a literal `*` for credentialed requests and for `Authorization`. The default `allowed_methods` now include PATCH.
- `use_static_files()` matches file extensions case-insensitively, so `LOGO.PNG` is sent as `image/png`. It also recognizes more types, including `mjs`, `webp`, `avif`, `ico`, `xml`, `pdf`, `webm` and `ttf`.
- `Accept: application/json; charset=utf-8` selects JSON instead of returning 406. As in ASP.NET Core, content negotiation ignores the `charset` parameter. An empty parameter, as in `application/json;`, is ignored too.
- `#[controller]` and `#[controller_route]` no longer need `async_trait` in scope. Remove `use asp_dot_rust::third_party::async_trait` where only these macros used it.
- A route with non-ASCII characters, such as `/café`, matches the percent-encoded path sent by clients. It used to return 404. Registering both spellings of one path is now a duplicate route and panics at startup.
- `tokio_when_all!` compiles. It takes one or more futures that return `Result` and stops at the first error. The caller no longer needs its own `tokio` dependency.
- `LOGGER::set_logger_capacity(0)` no longer makes the first log call panic. The capacity is raised to 1.

### 0.3.3 Change

| Old | New | Note |
| --- | --- | --- |
| `third_party::quick_xml` was 0.42 | It is 0.43 | Affects only code that uses this re-export directly. |
| Every `AspError` reaching the HTTP listener was logged as `Unhandled request error` at error level | An error with a response from `with_error_response` is handled when the response has not started: the listener sends its response and does not log it | An error without an attached response, or one raised after the response started, is still logged as unhandled. [Logging](docs/logging.md) |
| `AspError::with_response(response)` | `AspError::with_error_response(response)` | `with_response` is a deprecated alias and will be removed. |

## 0.3.2

### 0.3.2 New

- Sync and async controller actions can omit the return type or declare `-> ()`. The router preserves the response, so [streaming actions](docs/stream_response.md#streamed-response) can finish without returning `results::ok("")`. An untouched response defaults to **204 No Content**.
- `HyperConfig.max_socket_connections` and `HyperConfig.max_concurrent_requests` limit sockets and active requests across all HTTP and HTTPS listeners. The server closes excess sockets immediately and returns **503 Service Unavailable** for excess requests before middleware runs. [Server limits](docs/hyper_server.md)
- `HyperConfig.max_http2_requests_per_socket` limits concurrent streams per HTTP/2 connection. `HyperConfig.max_http_requests_per_socket_idle_timeout` limits the TLS handshake and the time a connection can stay idle.
- Inject `CfgRequire<WebHostConfig>` to read the application name, run ID, bind addresses and HTTP/HTTPS ports. [Configuration guide](docs/appsettings.md)
- `ASP_RS_ENVIRONMENT`, `ASP_DOT_RUST_ENVIRONMENT`, `builder.with_environment(name)` or the `--environment` (alias `--env`) command-line flag selects `Development`, `Staging` or `Production` case-insensitively. Priority, lowest to highest: `ASP_DOT_RUST_ENVIRONMENT`, `ASP_RS_ENVIRONMENT`, `--env`, `--environment`, then `with_environment`. As in ASP.NET Core, the environment defaults to `Production` when nothing selects it. An invalid value stops startup. Inject `CfgRequire<Environment>` to read the [environment](docs/appsettings.md#environment).
- `HyperConfig.action_timeout` sets a default deadline for controller actions and `app.map` handlers. `#[action_timeout(seconds)]` overrides it on a controller or action, and `0` disables it. Register `app.use_request_timeout()` to enforce it. At the deadline the request gets **408**, or an active stream is aborted, and `HttpContext.request_aborted` is signalled. [Action timeouts](docs/hyper_server.md#action-timeouts)
- `HttpContext::get_endpoint()` and `HttpRequest::get_endpoint()` expose the matched endpoint and its metadata. `HttpRequest::route_values()` and `query_values()` expose route and query parameters. [Routing guide](docs/routing.md)
- `BufferStream` supports [partial reads and replay](docs/model_binding.md#body-buffering-multiple-reads). `request.body.read_exact(n).await` reads across HTTP frames even with buffering disabled. It returns `UnexpectedEof` if the body ends early. To replay bytes, call `request.enable_buffering()` before reading and `request.seek_body(0)` afterward. Body binders still rewind the stream for the action.
- `builder.configuration.update::<HostBuilder>(|host| ...)` configures [DI validation](docs/dependency_injection.md#scoped-dependencies-in-long-lived-services) through `host.service_provider: ServiceProviderOptions { validate_scopes, validate_on_build }`. Both flags default to `true` in every environment. Inject `CfgRequire<HostBuilder>` to read the applied options. `builder.validate_scopes(bool)` and `ServiceProviderScope::validate_scopes(bool)` override scope validation alone. Child scopes inherit the setting. `scope_validation_enabled()` reports it.
- `ASP_RS_IP`, `ASP_RS_HTTP_PORT`, `ASP_RS_HTTPS_PORT`, `ASP_RS_TLS_CERT` and `ASP_RS_TLS_KEY`, or the same names with the `ASP_DOT_RUST_` prefix, set the bind address, listener ports and TLS files. The address and port variables and flags accept `;`- or `,`-separated lists, such as `ASP_RS_IP="0.0.0.0;::"`. Each value uses the environment priority, lowest to highest: `ASP_DOT_RUST_*`, `ASP_RS_*`, the command-line flag, then code. [Web application configuration](docs/appsettings.md#web-application-configuration)
- `builder.environment()` and `app.environment()` return the [environment](docs/appsettings.md#environment). `Environment` provides `is_development()`, `is_staging()` and `is_production()`. `Environment::get::<T>(suffix)` and `Environment::gets::<T>(suffix)` read and parse your own `ASP_RS_{suffix}` or `ASP_DOT_RUST_{suffix}` variable, the second as a `;`- or `,`-separated list.

### 0.3.2 Fix

- Setting `HyperConfig.header_read_timeout` to zero disables the HTTP/1 header timeout. Setting either `http2_keep_alive_interval` or `http2_keep_alive_timeout` to zero disables HTTP/2 keep-alive PINGs. The [connection idle timer](docs/hyper_server.md#connection-and-request-handling) remains independent.
- Slow uploads now share a [body read timeout](docs/hyper_server.md#upload-timeouts) across all reads of a request, even without timeout middleware. `HyperConfig.request_body_read_timeout` defaults to 30 seconds. Set it to zero to disable the limit. A timeout returns **408** or aborts an active response stream.
- The `websocket` feature now includes its Base64 dependency. The [echo example](docs/web_sockets.md) builds with `websocket` alone.
- Listeners wait 100 ms before retrying `accept()` after resource exhaustion, preventing a tight retry loop.
- The default `appsettings.toml` now resolves relative to the working directory on every platform. The built-in `hyper_server` binding follows the same file.
- Static file middleware checks decoded paths for filesystem roots, drive prefixes and remaining traversal segments before joining them to the document root.
- `utils::path::is_path_in_folder` canonicalizes the folder too and resolves `.` and `..` in a path that does not exist yet. It no longer returns `false` for files inside the folder on Windows, or `true` for a missing path that leaves the folder through `..`.
- A command-line argument that is not valid Unicode no longer panics at startup. `StartupArgsConfiguration` reads it lossily, with U+FFFD for invalid sequences, and logs a warning with its position.
- CORS middleware no longer returns 403 for a disallowed `Origin`. As in ASP.NET Core, the request continues without CORS headers, so the browser blocks cross-origin reads while same-origin requests that send `Origin` still work. A disallowed preflight gets 204 without CORS headers. Invalid `allowed_headers` or `exposed_headers` entries now panic when the pipeline is built instead of on each request.
- Request panic reports filter additional Rust runtime and framework frames from backtraces.
- [Body and form binders](docs/model_binding.md#errors) return HTTP 413 when an upload exceeds the body limit during reading, including chunked uploads. Read timeouts return 408 and other read failures return 400.
- `FromOptionBody<T>` binds `None` when the JSON or XML body is empty, instead of returning 422. A required `FromBody<T>` field reports it as missing.
- String action results send `Content-Type: text/plain; charset=utf-8`.
- An empty `Accept` header accepts any representation, as in ASP.NET Core, instead of returning 406.
- [TOML reloads](docs/appsettings.md#hot-reload) preserve registration order. Editing a lower-priority file no longer overrides a section supplied by a later file.
- `MemoryCacheService::get_or_update` runs the factory outside the cache lock, so the factory can access the cache. Concurrent misses can run several factories. An unexpired value inserted in the meantime takes precedence.
- `MemoryCacheService` no longer panics when an expiration in seconds, such as `u64::MAX`, overflows `Instant`. Such an entry never expires.
- Before headers are sent, [request panic handling](docs/stream_response.md#rules) clears stale response headers and sets `Cache-Control: no-store` on the 500 response.
- [WebSocket heartbeats](docs/web_sockets.md) pause while the receive queue is full, preventing false Pong timeouts when a handler reads slowly.
- A singleton registered with `add_instance` is already constructed, so dependency validation no longer requires its constructor dependencies to be registered.

### 0.3.2 Change

| Old | New | Note |
| --- | --- | --- |
| No server-wide socket limit | Up to 65,536 sockets on Unix, based on the soft file descriptor limit. 65,536 elsewhere. | TLS handshakes, idle sockets and upgraded WebSockets count toward the limit. Restart to change it. A value of `0` rejects every connection. |
| No server-wide request limit | 1,000,000 concurrent requests by default | A request holds its slot until middleware and the response body finish. A WebSocket upgrade releases the request slot. Restart to change the limit. A value of `0` rejects every request. |
| Hyper supplied the HTTP/2 stream limit | 20 concurrent streams per connection by default | Changes apply to new connections after reload. |
| No idle connection timeout | 30 seconds by default | Streaming responses keep the connection active. HTTP/2 PINGs do not reset the timer. Set `0` to disable both the idle and TLS handshake timers. |
| All fields in `[hyper_server]` were required | Omitted fields use `HyperConfig::default()` | An empty section restores all defaults. |
| `Application::run()` loaded TOML files | `ApplicationBuilder::build()` loads them in registration order | For file-backed entries, `update::<T>()` callbacks run again after each successful load or reload, in registration order. |
| Full static file responses were buffered regardless of size | Files larger than 64 KiB stream in chunks of up to 64 KiB | [Buffered compression](docs/compression.md#behavior) still applies to eligible full responses up to 64 KiB. |
| Background services ran independently of the web server | The web server runs as a [hosted service](docs/dependency_injection.md#hosted-services) | A hosted-service panic stops the other services, closes the listeners and aborts their connection tasks. |
| Controllers received `HttpContextRef` | Controller constructors and derived controllers accept `HttpContext` directly with [asp_dot_rust_macros 0.3.1](asp_dot_rust_macros/changelog.md#031) | `HttpContextRef` remains a deprecated alias. The router transfers exclusive access to the controller and recovers it when the context drops. [Controller injection](docs/dependency_injection.md) |

### 0.3.2 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `--ip`, `--http-port` and `--https-port` added a listener next to addresses and ports set in code | An address or port set in code replaces the matching flag and environment variables | To listen on several addresses or ports, call `with_ip` or `with_http_port` once per value in code. |
| `HttpContext::abort()` did nothing before the first write | Aborts the request even before headers and signals `HttpContext.request_aborted` | [Request cancellation](docs/middleware.md#request-cancellation) also stops pending pipelines on disconnect or listener shutdown. |
| `third_party::chrono` and `LogInfo.timestamp: chrono::DateTime<chrono::Utc>` | `third_party::time` and `LogInfo.timestamp: time::UtcDateTime` | Use `unix_timestamp()` for Unix seconds. The console keeps its default UTC output and accepts `time`'s strftime directives plus `%.3f`. [Logging guide](docs/logging.md#configuring-output) |
| Five-field `HyperConfig` literals | Four additional fields | Supply the new fields or append `..Default::default()`. |
| Registration on `ConfigurationService` and `load_all_async().await` | Register entries on `builder.configuration` or a standalone `ConfigurationServiceBuilder` and call `build()`. | Read values through `ConfigurationService`. `update` callbacks must be `Send + Sync + 'static`. |
| `Application.name`, `Application.runner_id` and the builder's public name, IP and port fields | `WebHostConfig.app_name`, `run_id`, `ip`, `http_port` and `https_port` | Configure listeners with the builder's `with_*` methods. |
| `request.path() -> &str` | `request.path() -> Cow<'_, str>` | The decoded path resolves `.` and `..` segments and preserves encoded slashes such as `%2F`. Use `request.raw_path()` for the original path used by routing. |
| `Route`, `RouteAttribute` and `route_attr` | `Endpoint`, `EndpointMetadata` and `metadata` | Replace `request.route_attributes()` and `request.route_attribute::<T>(key)` with `request.get_endpoint()` followed by `endpoint.metadata` or `endpoint.metadata.get::<T>(key)`. |
| `ResolvedRoute.router_info`, `path_params` and `query_params` | `route_info`, `route_values` and `query_values` | Each `DecodableValue<String>` exposes `value` and `is_decoded`. Failed decoding preserves the raw text. |
| `RequestBody` and `request.buffered_body()` | `BufferStream<Limited<Incoming>>` and `request.body.buffered()` | The buffer contains the bytes cached so far. `body.seek()` now takes `std::io::SeekFrom`. |
| `request.enable_buffering().await` read the entire body | `request.enable_buffering()` enables caching from the current position | Remove `.await` and handle errors when reading the body. |
| Body size errors used `BindError::BodyRead` | `BindError::PayloadTooLarge` | Add a case to exhaustive matches on `BindError`. The new variant maps to HTTP 413. |
| CORS accepted `"*"` with credentials enabled | The middleware rejects that combination when the pipeline is built | [List explicit origins](docs/middleware.md#cors-with-credentials) or disable credentials. |
| Cloned `HttpContext` handles could directly access the same state | Clones start inactive | Use references in helpers. Call `try_acquire()` before accessing a clone. |
| Manual `Controller::routing` returned a potentially borrowed result | Return `Result<Option<Box<dyn ActionResult>>, RoutingError>` | Return `Some(result)` for an owned result or `None` after writing it. [Borrowed action results](docs/stream_response.md#complete-response) require an explicit lifetime on a shared receiver's result. |
| `HttpRequest.keep_alive` | Field removed | Hyper manages connection reuse. |
| `use_request_timeout()` read `RequestTimeoutConfiguration.timeout_seconds` | `RequestTimeoutConfiguration` is removed. `use_request_timeout()` reads `#[action_timeout(seconds)]`, then `HyperConfig.action_timeout` | Zero now disables the limit. Without `use_request_timeout()`, neither setting has an effect. [Action timeouts](docs/hyper_server.md#action-timeouts) |
| The root provider created and cached scoped services | With `validate_scopes` enabled, resolving a scoped service from the root panics. This includes `add_instance(value, ServiceType::Scoped)` and lookups from transient or hosted-service constructors. | Resolve scoped services from `create_scope()`. Register a prebuilt scoped instance on the child scope that uses it. Call `validate_scopes(false)` to restore the old behavior. [Scoped dependencies](docs/dependency_injection.md#scoped-dependencies-in-long-lived-services) |
| `Application::run()` checked the service graph at startup | With `validate_on_build` enabled, `ApplicationBuilder::build()` panics on cycles, missing registrations, unbound traits, missing required configuration and singletons that depend on scoped services | Startup still checks late registrations, controllers and middleware. To defer the graph check to `run()`, set `validate_on_build = false`. `run()` then checks registrations, cycles and configuration but not singleton lifetimes; with `validate_scopes` enabled, a singleton is still checked when first created. |
| Singletons with a scoped dependency were rejected only at startup | With `validate_scopes` enabled, a singleton is also checked when first created in any scope, even if `validate_on_build` is disabled or it was registered after `build()` | Panics with `Captive dependency: ...` and the full path, including indirect paths through transients, keyed bindings and collections. |
| Lifetime checks always ran | `validate_scopes(false)` skips the singleton and middleware-constructor checks, including in `check_dependency_cycles()` | Checks for cycles, missing registrations and required configuration still run. |

## 0.3.1

### 0.3.1 New

- Static file responses advertise `Accept-Ranges: bytes`. A `GET` with a single bounded, open-ended or suffix byte range can now resume a download or fetch part of a file. The middleware streams the selected bytes with `206 Partial Content` and `Content-Range`. An unsatisfiable range returns `416` with `Content-Range: bytes */<length>`.
- Malformed ranges, multiple ranges and requests with `If-Range` fall back to the full file on `GET`. `HEAD` reports the full file length even when the request includes `Range`.

### 0.3.1 Change

- HTTPS listeners now configure the AWS-LC provider on each rustls server configuration. With rustls 0.23.48, TLS 1.3 prefers the hybrid post-quantum key exchange `X25519MLKEM768` when the client supports it.
- HTTPS listeners now load PEM certificate chains and private keys through `rustls::pki_types`, replacing the unmaintained `rustls-pemfile` crate. [RUSTSEC-2025-0134](https://rustsec.org/advisories/RUSTSEC-2025-0134.html)
- Removed the unused direct dependency on `memchr` and the unused build dependency on `chrono`. Logging still uses `chrono` at runtime.

### 0.3.1 Fix

- Applications built with `https` or `full` can start with only an HTTP port. The server requires a TLS certificate and key only when an HTTPS port is configured.
- Enabling `jwt_auth` now selects the AWS-LC cryptographic backend for `jsonwebtoken`. On Windows x86-64 MSVC, the build enables the `prebuilt-nasm` feature of `aws-lc-rs`.
- Static file read errors now return an empty `500 Internal Server Error` before the response starts. If streaming has already started, the middleware aborts the response.

## 0.3.0

The license for `asp_dot_rust` changed from MIT to MPL-2.0. The `asp_dot_rust_macros` crate uses MIT.

### 0.3.0 New

- `Application::Use` registers inline async middleware. Call `next(ctx).await` to continue the pipeline or write a response and return early. [Middleware guide](docs/middleware.md)
- HTTPS listeners support PEM certificate chains and private keys. Enable `https` and call `with_https_port(port, cert_path, key_path)`, or configure `--https-port`, `--tls-cert` and `--tls-key`. [Server guide](docs/hyper_server.md)
- Controller actions can register `CONNECT` with `#[route(["GET", "CONNECT"], "/ws")]`. Incoming HTTP extensions are available through `HttpRequest::extensions`.
- `Application::map` registers async handlers in the same router as controller actions. A pattern such as `/users/{id}` accepts any HTTP method and exposes the decoded `id` to the handler. Registering a mapped handler and a controller action for the same pattern is an error. [Routing guide](docs/routing.md)
- CORS advertises all policy methods for a mapped endpoint, the intersection of policy and registered methods for a controller route, and no methods for an unmatched path.
- Added WebSocket middleware and `HttpContext::web_sockets()` for HTTP/1.1 Upgrade and HTTP/2 extended CONNECT, with origin restrictions, subprotocol selection and configurable keep-alive and size limits (`max_message_size`, `max_frame_size`). `WebSocket::close_async` drops the connection when `WebSocketOptions::close_timeout` expires (one second by default). [WebSocket guide](docs/web_sockets.md)
- `Serv<dyn Trait>` is supported. Register a trait implementation with `ServiceProviderScope::add_singleton_as::<dyn Trait, T>(|service| service)` and inject it with `#[inject]`, `#[controller_inject]`, `#[middleware]` or `#[derive(DependencyInjectableService)]`. `get_service::<dyn Trait>()` resolves it directly.
- Multiple implementations: a trait can be bound many times. `Serv<dyn Trait>` resolves the last binding and the new `Servs<dyn Trait>` resolves all of them in registration order.
- Keyed services: `add_keyed_singleton_as` and `#[di(key = "...")]` on a `Serv<dyn Trait>` or `Servs<dyn Trait>` field or parameter. Keyed and non-keyed bindings are separate.
- Startup dependency validation follows trait bindings, keys and `Servs`. A `Serv<dyn Trait>` without a binding is reported as an unbound trait.

### 0.3.0 Fix

- The default console logger starts on the next logger call inside Tokio even if the application builder first logged outside a runtime. It can also restart after its previous runtime shuts down. [Logging guide](docs/logging.md)
- Expired memory-cache entries miss immediately. Async cache factories run outside the cache lock and preserve an unexpired value written while the factory was running.
- `AppQueueService` keeps the first item enqueued and supports enqueue and dequeue through a shared reference. Each queue marker and value type has its own FIFO queue.
- Static files handle GET and HEAD and forward other methods to the next middleware. HEAD returns the file length without reading the body.
- Body binders apply their missing-header defaults to an empty media type, including a parameter-only `Content-Type`. Controller QUERY actions still require a media type. [Model binding](docs/model_binding.md)

### 0.3.0 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| Basic and JWT authentication were included by default. | Enable `basic_auth` or `jwt_auth` for the middleware you use. | Only `controller` is enabled by default. `full` enables controllers, both authentication schemes, HTTPS and WebSockets. |
| Controller APIs were always available. | Controller registration, macros and body binders require `controller`. | With `default-features = false`, use `Application::map` for direct handlers or explicitly enable `controller`. |
| `with_https_port(port)` | `with_https_port(port, cert_path, key_path)` | Enable `https` and supply both PEM files. |
| `services::service_provider::service_provider_scope::ServiceProviderScope` | `services::service_provider::ServiceProviderScope` | Update imports that used the nested module. |
| `Application::add_middleware::<T>()` | `Application::use_middleware::<T>()` | Registers middleware constructed through dependency injection. |
| `Application::add_middleware_factory` | `Application::use_factory` | Rename the method at each factory registration. |
| `MemoryCacheBackgroundService` | `MemoryCacheCleanerBackgroundService` | Update direct imports. `add_memory_cache()` registers the cleaner automatically. |
| `HttpRequest::request_id` and `HttpContext::service_provider` used `ReadOnly<T>`. | These fields use `ReadOnlyInternal<T>`. | Read access through dereferencing still works. Update explicit wrapper types. |
| Manual controllers implemented `Controller` independently of injection. | `Controller` requires `DependencyInjectableController`. | Implement the injector or use a controller injection macro. |
| `RoutingService::get_allowed_methods(path)` returned `HashSet<http::Method>`. | It returns `Option<HashSet<http::Method>>`. | Handle `None` for an unmatched path, `Some(empty_set)` for an endpoint accepting any method, and `Some(nonempty_set)` for explicitly registered methods. |
| `ServiceType::Scope`, `add_scope`, `add_scope_as`, `add_keyed_scope_as` | `ServiceType::Scoped`, `add_scoped`, `add_scoped_as`, `add_keyed_scoped_as` | Update scoped lifetime registrations and matches on `ServiceType`. |
| Manual `DependencyInjectableService` implementations could omit dependency metadata. | Every implementation must define `fn dependencies() -> Dependency`. | Declare all constructor dependencies. Use `Dependency::default()` for a service with none. |
| The root provider could resolve scoped services. | Resolving a scoped service from the root panics, including through a transient. | Resolve it from a child scope created with `create_scope()`. |
| A singleton could capture a scoped service. | Startup rejects direct and transitive singleton-to-scoped constructor paths. | Acquire a child scope per operation when scoped work is needed. |
| The hidden metadata API exposed `ServiceDependencies` and a `Dependency` enum. | `ServiceDependencies` was removed. `Dependency` is a struct with `constructor` and `inject_call` lists of `DependencyEdge`. | Update manual metadata declarations and consumers. |

## 0.2.12

### 0.2.12 New

- `#[query("/search")]` and `#[route(["QUERY"], "/search")]` register HTTP QUERY actions. A missing or blank `Content-Type` produces 400. A media type rejected by the body binder produces 415.
- Route registration supports multiple paths for an action and reports duplicate controllers, duplicate method/path registrations and conflicting path patterns at startup. Registration errors identify the action and point to its route attribute. `#[cfg]` on an action also controls its registration and dispatch.
- `FromBody<T>` binds one top-level JSON member or XML child element. `FromForm<T>` binds one URL-encoded form field. `Body<T>` and `Form<T>` bind whole payloads. An action can combine several binders of the same body format, including whole-payload and field binders. The request is buffered once and remains readable from the start. Each body field binder parses the document separately.
- `#[bind(name = "abcd", default = "aaaa", validate_default = false)]` selects a request key and supplies a fallback for an absent route, query, form or body field. `validate_default` defaults to `true`. Supplied values still go through binding and validation, even when they equal the fallback. Empty query/form values and explicit JSON `null` count as supplied. A route default applies only after the URL matches. Raw Rust argument names such as `r#type` bind the key `type`.
- `#[validate(...)]` checks route, query, form and body fields before the action runs. `length` counts Unicode scalar values. `range`, `min` and `max` check finite numbers with inclusive bounds. Extension traits on `ControllerActionFieldValidate` can supply custom rules. Whole `Body<T>` and `Form<T>` DTOs can implement `Validate`. A failed rule returns 422 and identifies the field.
- Path, query and URL-encoded form fields accept types implementing `FromStr + 'static`, including `Uuid`, `IpAddr` and user types. Types with a custom parser can implement `FromParamValue`. `FromParamField`, `RequiredField`, `OptionalField` and `FieldError` distinguish missing and invalid query/form fields.
- `FromOptionQuery<T>`, `FromOptionForm<T>` and `FromOptionBody<T>` are aliases for the corresponding binder of `Option<T>`. An absent optional field yields `None` unless it has a default. A supplied value must parse. An optional JSON field accepts explicit `null`, while a missing required `FromBody<serde_json::Value>` yields `MissingField`. Field rules skip `None`. Path parameters require a concrete value.
- `controller::results` provides typed `RouteResult<T>` status helpers such as `ok`, `created`, `bad_request` and `no_content`, with PascalCase aliases. Use `headers_mut()` for response headers and `with_location()` or a redirect helper for a validated `Location` header. Custom results can borrow request data and write a buffered or streaming body. `HttpResponse::has_finished()` lets middleware detect a completed or aborted stream.
- Serializable models and collections negotiate JSON or XML using `Accept`, including weights and wildcards. JSON is the default. Negotiated responses set `Vary: Accept` and return 406 when no offered format is acceptable. Strings produce UTF-8 text. `Json`, `Xml` and `Raw` select a fixed representation.
- Controllers and middleware support field injection through `#[derive(DependencyInjectableController)]` and `#[derive(DependencyInjectableMiddleware)]`. Middleware constructor dependencies resolve when the pipeline is built. Extra parameters on `invoke_async` resolve from the request scope. Controller injection receives the current `HttpContextRef`.
- `third_party` now also re-exports `chrono`, `http`, `http_body`, `http_body_util`, `jsonwebtoken`, `matchit`, `quick_xml` and `serde_urlencoded`.

### 0.2.12 Fix

- Route lookup trims trailing slashes just as registration does. `/items`, `/items/` and `/items///` reach the same action. Path parameters are percent-decoded after matching, so `/files/a%2Fb` binds `a/b` as one parameter.
- Query and URL-encoded form fields decode `+` as a space and `%2B` as a literal plus. Repeated keys select their last value. The query parser skips empty or undecodable keys and preserves invalid UTF-8 values for binding errors. A bare boolean flag or an empty boolean value binds `true`. The optional query and form bool binders expose `.flag()`.
- CORS handles `OPTIONS` as a preflight when `Access-Control-Request-Method` is present on a qualifying cross-origin request. Ordinary OPTIONS requests reach routing. The default CORS method set includes QUERY. CORS and compression preserve existing `Vary` entries.
- Compression can use its defaults without a registered `CompressionConfiguration` and removes strong ETags when encoding changes the body. A timeout before headers are sent returns a plain-text 408 with `Cache-Control: no-store` and clears stale representation, framing and redirect headers. A timeout after headers have been sent aborts the stream. A successfully served static file sets status 200 and its content length.
- Rate limiting updates the sliding window and block state together for each client IP and periodically evicts inactive entries. Concurrent requests from the same client share the same limit.
- HTTP listeners bind the configured IP/port combinations in a deterministic order. Startup reports a required bind failure. When IPv4 wildcard binding succeeds, an unavailable IPv6 wildcard listener is skipped with a warning. Port 8080 is selected only when both port lists are empty. This version serves HTTP listeners only.

### 0.2.12 Change

| Old | New | Note |
| --- | --- | --- |
| A HEAD request required an explicitly registered HEAD action | HEAD selects that action when available and otherwise dispatches to GET | Buffered and streaming responses send headers only. Buffered GET fallbacks retain the representation length. `Allow` and `get_allowed_methods()` still list only explicitly registered methods. |
| Swagger generated OpenAPI 3.0.3 and used the controller and action names for each operation ID | OpenAPI 3.2.1 supports `query`, `trace` and `additionalOperations`. Duplicate operation IDs include the method and path. | Register `builder.add_swagger_gen()` before `build()`, then call `app.use_swagger()` to serve `/swagger` and `/swagger/v1/swagger.json`. Read registered operations through `OpenApiService::registered_operations()`. |
| Service cycles were checked during `build()` | `Application::run()` loads configuration and installs routing before checking the service graph for cycles, missing services and configuration dependencies | Errors identify the dependency path before listeners open. All `Cfg*` wrappers require a registered type, and `CfgRequire<T>` requires a populated entry. Generated controller and middleware invocation code checks direct registrations. |
| The running server held the application after pipeline construction | Startup consumes the middleware and hosted-service factories | Data used only during construction can be released while the pipeline serves requests. |
| The default watched filename was `appsetting.toml` | The default is `appsettings.toml` | Rename the file or register its path explicitly. |
| Request panic logging included the connection ID, request ID and panic payload | With `panic = "unwind"`, the report includes both IDs, the panic location, thread and backtrace | Before headers are committed the client receives 500. Afterward the server terminates the stream. Builds using `panic = "abort"` set `X-AspRs-Panic: abort` and retain process-abort behavior. `LOGGER::is_running()` exposes the logger state. |

### 0.2.12 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `FromBody<T>` and `FromForm<T>` read whole payloads | They now read a single named field | Use `Body<T>` or `Form<T>` for the whole payload. `Body<String>` and `Form<String>` read raw text. |
| `FromOptionQuery<T>` was a tuple struct and `bind` returned `Self` | It is an alias for `FromQuery<Option<T>>` and `bind` returns `Result<Self, BindError>` | Handle 422 for an invalid supplied value. Use `FromQuery(value)` as a constructor or pattern. `.0`, dereferencing and `into_inner()` still work. |
| Custom types could implement both `FromStr` and `FromParamValue` | The blanket `FromParamValue` implementation covers `FromStr + 'static` | Remove overlapping implementations. Query/form binders use `FromParamField<Marker>` for required and optional fields. |
| `ResolvedRoute::path_params` and `query_params` held `String` values | Both maps hold `Result<String, String>` | `Ok` holds decoded text and `Err` holds the original invalid input. Route binding failures return 404 and query binding failures return 422. |
| Matches on `BindError` covered the old variants | `MissingField`, `ParseField` and `Validation` also map to 422 | Add arms to exhaustive matches. |
| `PresetResponse`, raw byte results and the previous `ActionResult` methods | Use `controller::results` and `ActionResult: Send + Sync` | Wrap bytes in `Raw` to preserve a binary response. For custom results implement `status_code`, `write_header` and `write_body_async` as needed. |
| Manual dispatch used `Routing`, and `Middleware` included construction | `Controller` dispatch returns `Result<Box<dyn ActionResult + '_>, RoutingError>`. Middleware construction uses `DependencyInjectableMiddleware::inject`. | Migrate manual implementations. `Routing` remains a deprecated alias for `Controller`. |
| `RoutingServiceBuilder::add_controller_route` accepted separate route components and an invoker. `build()` returned `RoutingService`. | `add_controller_route` accepts a root and an `ActionRoute`. `build()` returns `(RoutingService, OpenApiService)`. | Update manual registrations and callers that build the routing service directly. |
| Controllers could use `ShareMutPtr` directly, and the request ID and request service provider were mutable | `ShareMutPtr` is private. `request_id` and the request's `service_provider` use `ReadOnly<T>`. | Use `http_context::HttpContextRef` for the controller context. Import `ArcAny` from the crate root. |
| `HttpRequest::max_body_size` exposed the body limit | The field was removed | Use `#[max_body_size(bytes)]` to configure a route. A manual `max_body_size` attribute of the wrong type now falls back to `HyperConfig::max_request_body_size`. |

See [model binding](docs/model_binding.md), [routing](docs/routing.md), [dependency injection](docs/dependency_injection.md), [middleware](docs/middleware.md), [Swagger](docs/swagger.md) and the [companion macro changelog](asp_dot_rust_macros/changelog.md).

## 0.2.11

### 0.2.11 New

- Basic and JWT Bearer authorization middleware: `use_authorize_basic()` parses Basic credentials and `use_authorize_bearer()` validates JWTs using `JwtAuthConfiguration`; both store the resulting `AuthUser` under `"user"`.
- Automatic Swagger / OpenAPI: call `use_swagger()` after `add_controllers()` to serve Swagger UI at `/swagger` and an OpenAPI 3.0 document at `/swagger/v1/swagger.json`. The document is generated from registered routes. See `docs/swagger.md`.

### 0.2.11 Fix

- Fix configuration registration and startup loading order so configured values are available when middleware and services are constructed.

## 0.2.10

### 0.2.10 New

- Model binding: action parameters `FromRoute<T>`, `FromQuery<T>`, `FromOptionQuery<T>`, `FromBody<T>`, `FromForm<T>` are resolved by the `#[controller_route]` macro (argument name = key). Route miss/parse → 404; query/body/form miss/parse or Content-Type mismatch → 422. At most one `FromBody` or `FromForm` per action. `String` body is raw UTF-8; other types use serde. See `docs/model_binding.md`.
- Request body buffering: `HttpRequest::enable_buffering` loads the body into memory; `seek_body(0)` rewinds for another read (ASP.NET EnableBuffering). `request.body` is `RequestBody` (`Stream` | `Buffered`).
- Async dependency injection: `DependencyInjectableService::inject` is `async` and has an `on_service_created` hook that runs after the service is created, `ServiceProviderScope::get_service::<T>()` is `async` and returns `Serv<T>`. The middleware pipeline and the hosted services are built when the application runs, `#[derive(DependencyInjectableService)]`, `#[inject]` and `#[middleware]` generate the async code.
- Every configuration is reloadable (the `draft/reloadable_cfg` design): `ConfigurationService` has `add_toml_file(path, watch_file_change)`, `configure::<T>(key)`, `configure_entry::<T>(key, allow_file)`, `insert::<T>(|cfg| ...)` and `get::<T>()` that returns a `CfgReload<T>`.
- `configure::<T>()` reads nothing, the value is empty until `ConfigurationService::reload_all_async()` runs, `Application::run` calls it before the middleware pipeline is built and a port is opened.
- TOML files are watched by default by `ConfigurationWatcherBackgroundService`, which `ApplicationBuilder::build()` adds. It watches the folder of each file, so a file replaced by an editor or created later is reloaded too, and it waits 2 seconds after the last change. Only the entries that are allowed to follow the file are updated.
- `CfgEntryAllowReloadFile` (`NotAllowed`, `Allowed`, `AllowedRegexPattern`, `AllowedAll`) tells which files may update an entry, `configure::<T>()` uses `AllowedAll`.
- A file that cannot be read or parsed, a section that does not match the type and a section that is not in the file keep the current values, the first two are logged as a warning.
- `CfgReload<T>::capture()` gives the value now as a `CfgOption<T>`, `CfgOption<T>` has `has_value()`, `unwrap()` (returns `CfgRequire<T>`, panics when there is no value) and `unwrap_or_default()`.
- The injection macros inject `CfgReload<T>` with `get::<T>()`, `CfgOption<T>` with `get::<T>().capture()` and `CfgRequire<T>` with `get::<T>().capture().unwrap()`.
- `asp_dot_rust::third_party` re-exports `tokio`, `toml` and `async_trait` for the generated code.
- Dependencies: `serde_json` 1.0.154, `quick-xml` 0.42.0 (`serialize`), `serde_urlencoded` 0.7.1, `notify` 8.2.1 and `notify-debouncer-full` 0.7.0 (file watcher), `regex` 1.13.1 (`AllowedRegexPattern`); updated `arc-swap` 1.9.4, `toml` 1.2.1, `uuid` 1.29.1.

### 0.2.10 Change

| Old | New | Note |
| --- | --- | --- |
| body limit only inside `Limited` | `HttpRequest::max_body_size` on the request | so the action can read the limit in use for that request |
| `Cfg<T>` | `CfgOption<T>` | `Cfg<T>` is a deprecated alias of `CfgOption<T>` and will be removed |
| `add_toml_cfg(path)` and `add_optional_toml_cfg(path)` | `add_toml_file(path, watch_file_change)` | nothing is read until `reload_all_async()`, a file that is missing or not valid TOML is skipped and logged instead of a panic |
| `insert::<T>(value)` | `insert::<T>(\|cfg\| ...)` | `T: Default`, the closure changes the default value |
| `add_custom_configuration(impl FnOnce(&mut T))` | `add_custom_configuration(impl Fn(&mut T))` | the closure is the one `insert` takes |
| several files with the same section: unspecified which one wins | the file added last wins | deterministic |
| `Cfg::unwrap()` returned `Arc<T>` and `CfgRequire::unwrap()` existed | `CfgOption::unwrap()` returns `CfgRequire<T>`, `CfgRequire::unwrap()` is removed | `CfgRequire<T>` derefs to `Arc<T>`, the fields of `T` are used directly |
| `ApplicationHostedService` held `Box<dyn BackGroundService>` | `ApplicationHostedService` holds a `HostedServiceFactory` | the service is created when the application runs |
| `asp_dot_rust::__async_trait` (hidden) | `asp_dot_rust::third_party::async_trait` | `third_party` also has `tokio` and `toml` |

### 0.2.10 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `HttpRequest::body: Limited<Incoming>` | `HttpRequest::body: RequestBody` (`Stream` \| `Buffered`) | allow buffering and `seek_body(0)` so the body can be read more than once |
| `DependencyInjectableService::inject(scope) -> Self` | `async fn inject(scope) -> Self` and `on_service_created` | a service can await while it is created, implement it with `third_party::async_trait` |
| `ServiceProviderScope::get_service::<T>() -> Arc<T>` | `async get_service::<T>() -> Serv<T>` | needs `.await`, `Serv<T>` derefs to `Arc<T>` |
| the tuple field of `Serv`, `Cfg`, `CfgRequire` and `CfgReload` is public | the field is `pub(crate)` | use the `Deref`, `unwrap()` or `capture()` |
| `ConfigurationService::get::<T>() -> Option<Arc<T>>`, `require::<T>()` and `get_reload::<T>()` | `get::<T>() -> CfgReload<T>` | the only getter, use `.capture()` or `.capture().unwrap()` |
| `configure::<T>(section)` parsed the section at once and panicked when it was missing | `configure::<T>(key)` reads nothing, the value is empty until `reload_all_async()` | a missing section leaves the configuration without a value, check `has_value()` |
| `configure_optional`, `configure_reload` and `reload_all()` | removed | `configure::<T>()` is reloadable and `reload_all_async()` reads every file |
| `CfgReload<T>` held `Arc<ArcSwap<T>>` | `CfgReload<T>` is a handle with `capture()` | its value is empty until the configuration is loaded |

## 0.2.9

### 0.2.9 New

- `max_request_headers_size` (431) and `max_request_body_size` (413, by the declared `Content-Length`) are now applied.
- `#[max_body_size(bytes)]` sets the request body limit of a route (it is the route attribute `max_body_size`, so it can also be set on the controller impl as a default), routes without it use `max_request_body_size`. See `docs/routing.md`.
- Built-in attribute macros such as `#[max_body_size(..)]` are `#[attr(name = value)]` with a typed value; they are declared in one place (`for_each_attr_alias!` in `controller/extra_attribute.rs` of the macros crate) and need no import of `attr`.
- `#[attr(key = value, ...)]` sets attributes of a route, on the controller impl as defaults for its routes or on an action to override a key. A value is stored as its own type and read back as exactly that type (`5` is an `i32`, `5u8` a `u8`) with `HttpRequest::route_attribute::<T>(key)`, `HttpRequest::route_attributes()` or `Route::attributes()`. See `docs/routing.md`.

### 0.2.9 Fix

- Fixed: with several ports only the first one was served (ip and port were zipped), now every ip is served on every port.
- Fixed: `with_any_ip` failed on a host without IPv6 or when `[::]` already covers IPv4; `0.0.0.0` is bound first and `[::]` is skipped with a warning if it can not be bound.

### 0.2.9 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `HttpRequest::body: Incoming` | `HttpRequest::body: Limited<Incoming>`; `from_http` takes the body limit | enforce per-request body size limit |
| `RouteAttribute::get(&'static str)` | `RouteAttribute::get(&str)` | allow non-static attribute keys |

## 0.2.8

### 0.2.8 New

- Stream response: a complete response (controller result, `response.body`) is written into the stream when the pipeline ends; other data is sent with `response.write_async(bytes)`. See `docs/stream_response.md`.
- Response API in the style of ASP.NET: `has_started` (HasStarted), `start_async` (StartAsync), `write_async` (WriteAsync), `complete_async` (CompleteAsync) and `HttpContext::abort` (Abort). `write_bytes_async` writes owned bytes without copying them.

### 0.2.8 Change

| Old | New | Note |
| --- | --- | --- |
| pipeline always in one task | pipeline runs in its own task only when it waits after the head is sent | avoid an extra task when the response is complete |
| status 204 / 304 could still get `Content-Length` | no `Content-Length` for 204 or 304 | match HTTP rules for bodies |

### 0.2.8 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `write_async` did not truly write to the connection | `write_async(impl AsRef<[u8]>) -> io::Result<()>` writes to the connection | real streaming like ASP.NET WriteAsync |
| `write_headers_async` / `write_response_async` / `write_body_async` | `start_async` / `complete_async`; `write_body_async` removed | clearer ASP.NET-style names |
| `HttpResponse::keep_alive`, `move_to_http_response` | removed | connection is managed by hyper |

## 0.2.7

### 0.2.7 New

- Middleware in the style of ASP.NET: it holds the next middleware (`MiddlewareNext`) given to its constructor and the pipeline is built once at run. See `docs/middleware.md`.
- New `#[middleware]` on `impl T { fn new(next, ..); async fn invoke_async(&self, ctx, ..) }`, it generates `Middleware`, `Middleware` and `Middleware`. Parameters of `invoke_async` are injected on every request (as scoped from HttpContext).
- New `CompressionMiddleware` (`app.use_compression()`): gzip, deflate, brotli and zstd response compression chosen from `Accept-Encoding`, built on `async-compression`. See `docs/compression.md`.
- New `CompressionConfiguration` and `CompressionLevel` (`enable_gzip`, `enable_deflate`, `enable_brotli`, `enable_zstd`, `min_size`, `level`), can be bound from a TOML section.

### 0.2.7 Change

| Old | New | Note |
| --- | --- | --- |
| `add_middleware_instance` | `add_middleware_factory` | pipeline is built once; middleware holds `MiddlewareNext` |
| `middleware!` bodies and per-request `LOGGER::trace` of each middleware | `next.call_async(ctx)`; per-request trace removed | less noise, clearer next-call style |

### 0.2.7 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| previous middleware registration style | ASP.NET Core style (`MiddlewareNext`, factory registration) | one pipeline model aligned with ASP.NET |

## 0.2.6

### 0.2.6 Fix

- Fixed: logging disable via `LOGGER::disable()` at start did not work.

## 0.2.5

### 0.2.5 New

- `LOGGER::enable_default_logger()` / `LOGGER::disable_default_logger()` let you turn off the built-in console sink while still sending logs to your own receiver via `LOGGER::spawn_log_receiver()`.
- `HttpRequest` now carries a `request_id: Ulid` (per request) and `connection_id: Arc<Ulid>` (shared across all requests on the same keep-alive connection), currently surfaced in the "Unhandled panic" error log line.
- New `HyperConfig` settings: `header_read_timeout`, `http2_keep_alive_interval`, `http2_keep_alive_timeout` (seconds; default 10 / 20 / 10). HTTP/1.1 connections now time out while waiting for request headers, and HTTP/2 connections use PING-based keep-alive to detect dead peers. Falls back to `HyperConfig::default()` if not explicitly registered.
- Added `HttpHeader::append_str` / `append_string` to append a header value instead of replacing it.

### 0.2.5 Change

| Old | New | Note |
| --- | --- | --- |
| `LOGGER::set_enable(bool)` | `LOGGER::enable()` / `LOGGER::disable()` | disable no longer tears down the background logger task |
| log format with optional time | default `[{level}] {timestamp} {message}`; time always on | simpler, consistent format |
| `Application::run()` ignored listener bind/serve errors | panics with a clear message | fail fast at startup |
| manual `AuthorizeMiddleware` DI | derives `DependencyInjectableService` | less boilerplate |

### 0.2.5 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `AspDotRustHttpHeader` | `HttpHeader` | shorter public name |
| public `http_context::http_context` / `http_context::http_header` modules | re-exports `HttpContext` / `HttpHeader` only | hide internal module layout |
| `LOGGER::set_enable`, `with_time`, `with_request_id`, `with_connection_id` | removed (see New / Change) | simpler logger API; timestamp always present |

## 0.2.4

### 0.2.4 New

- Dynamic path parameters (`/{id}`) are now supported and extracted per request into `http_context.request.routing_info.path_params`.
- Route resolution now distinguishes `404 Not Found` from `405 Method Not Allowed` instead of collapsing both into one outcome. A `405` response now also sets the `Allow` header with the methods that are actually registered for that path.
- `#[controller_route]` can now be used with no argument for an empty root prefix, instead of requiring `#[controller_route("")]`.
- Added unit tests for `RoutingServiceBuilder` and `RoutingService` (duplicate route/controller panics, route conflict panics, path parameter extraction, query string parsing, `404`/`405` resolution, `get_allowed_methods`).
- `HttpResponse` sends a `Server: ASP.RS` header by default.

### 0.2.4 Change

| Old | New | Note |
| --- | --- | --- |
| conflicting dynamic segments dropped silently | `RoutingServiceBuilder::build()` panics with the conflict | catch route design errors at startup |
| query decode only values; flags without `=` dropped | decode key and value; flag without `=` kept as `""` | correct query semantics |
| higher per-request routing allocations | reduced allocations on the routing path | lower memory use per request |

### 0.2.4 Breaking Change

| Old | New | Note |
| --- | --- | --- |
| `HttpRequest` path/version getters; `client_addr` / `local_addr` | public `uri` / `http_version`; `path()` / `query_string()`; `client_socket_addr` / `local_socket_addr`; `routing_info` | clearer fields; routing resolved before request is built |
| `HttpContext::routing_info` | removed; lives on `HttpRequest::routing_info` | single place for route resolution |
| `HttpResponse::version` | removed | unused |
