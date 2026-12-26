<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## Fix

- Models are sent as JSON to a client that accepts `*/*`, as in ASP.NET Core. Browsers rank `application/xml` above `*/*`, so they used to get XML, or a 500 for a model that XML cannot represent. [Action results](../docs/routing.md#action-results)
- An action result that fails to serialize logs an error. It returned 500 without a trace in release builds.
- `Raw`, `Json`, `Xml` and models keep a `Content-Type` that the action sets, such as `image/png` or `application/problem+json`. They used to replace it. [Action results](../docs/routing.md#action-results)
- `Set-Cookie` and `Vary` headers of an action result or an error response are added to the ones that middleware has set. They used to replace them, so a session cookie could get lost.
- The 400, 401, 404, 405, 429 and unhandled 500 responses of the framework have the `Content-Type` `text/plain; charset=utf-8`. Browsers had to guess the type. Binding errors now name the charset too.
- An HTTP/1.x request with several `Host` headers or an invalid one gets 400, as RFC 9112 requires. A request without the header is still served. [Connection handling](../docs/hyper_server.md#connection-and-request-handling)
- `#[derive(DependencyInjectableService)]` accepts generic structs, such as `Repository<T>`. It used to fail to compile. Needs the matching `asp_dot_rust_macros`. [Generic services](../docs/dependency_injection.md#generic-services)
- A CORS preflight for a path without a route lists the methods of the policy. The list was empty, so browsers blocked requests that static files or other middleware answer. [Resolving a request](../docs/routing.md#resolving-a-request-found--notfound--methodnotallowed)
- Entries logged just before the process ends are written to the console, also when startup panics. They could get lost, for example the reason why a configuration file was skipped. [Logging](../docs/logging.md#known-limitations)
- `use_compression()` uses brotli level 5 instead of 11 by default. 64 KB of JSON take about 2 ms instead of 100 ms and get about 18% larger. PDF, WOFF, Office and archive files are no longer compressed again. [Compression](../docs/compression.md)

## Change

| Old | New | Note |
| --- | --- | --- |
| `Accept: application/xml, */*;q=0.1` selected XML | It selects JSON | Leave out `*/*` to get XML. |
| `Raw`, `Json` and `Xml` always sent their own `Content-Type` | A type set earlier in the pipeline is kept | Remove a `Content-Type` that middleware sets before the action when it does not describe the result. |
| Framework errors such as 404 had no `Content-Type` | They are `text/plain; charset=utf-8` | Middleware that replaces the body of such a response must also set its type. |
| HTTP/1.x requests with several `Host` headers or an invalid one were served | They get 400 | Send one `Host` with a host name or an IP address and an optional port. |

## asp_dot_rust_macros

- `#[derive(DependencyInjectableService)]` accepts generic structs. Bound each type parameter with `Send + Sync + 'static`.
