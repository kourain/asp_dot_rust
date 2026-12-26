<!-- Move this text to changelog.md, below the version that contains it, and delete the file. -->

## Fix

- Routing resolves `.` and `..` segments, including encoded dots, before it matches a route, as Kestrel does. It used to match the path as sent, so a request could reach a route that a check of `request.path()` in middleware did not see. [Request paths](../docs/routing.md#request-paths)
- `use_rate_limit()` keeps counting the requests from before a block. With `block_duration_seconds` shorter than `limit_seconds`, each block used to give the client a new quota.
- `use_authorize_bearer()` refuses the public default `secret_key` and an empty one at startup. Anyone could sign a token for a server that ran with them.
- Errors in a TOML file are logged with the file and the line or key, but without the configured value, which can be a secret. [Missing files and sections](../docs/appsettings.md#missing-files-and-sections)
- `use_static_files()` no longer serves files and folders whose name starts with a dot, such as `.env` or `.git`. `/.well-known/` stays public. On Windows it also skips hidden and system files, alternate data streams, and names that end in a dot or a space. [Static file paths](../docs/middleware.md#static-file-paths)
- A client that stops reading a response is disconnected after twice `max_http_requests_per_socket_idle_timeout`, by default 60 seconds. It used to keep its request slot and the buffered response for as long as it liked. A slow client that keeps reading is no longer cut off at the end of a response. [Connection handling](../docs/hyper_server.md#connection-and-request-handling)
- A client that still uploads can read an early response, such as 413 or 401. The server closed the connection at once, which often destroyed the response on its way. [Connection handling](../docs/hyper_server.md#connection-and-request-handling)
- Connections that a client breaks are logged at the Debug level with the client address, and a missing default `appsettings.toml` as information. Both used to be errors. [Logging](../docs/logging.md#built-in-request-logging)

## Change

| Old | New | Note |
| --- | --- | --- |
| `use_authorize_bearer()` started with the default `JwtAuthConfiguration` | Startup fails | Set `secret_key` in code or in a TOML file. |
| `use_static_files()` served dot files, and hidden files on Windows | They continue down the pipeline, which usually ends in a 404 | Rename a file that must be public, or serve it from an endpoint. |
| A paused download stayed open | It is closed after 60 seconds by default | Clients can resume with a `Range` request. Raise the idle timeout, or set it to `0` to disable the limit. |
