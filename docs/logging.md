# Logging

`LOGGER` publishes log entries and formatting commands to a Tokio broadcast channel. With the console sink enabled and running, a background task formats entries and writes to stdout or stderr. Calls to `with_level`, `with_format`, `with_time_format` and `with_color_output` enqueue commands for that task.

## Core concepts

| Concept | Type | Purpose |
| ------- | ---- | ------- |
| Facade | `LOGGER` (unit struct, all `fn`s are `pub fn` on the type itself) | The API you call from anywhere in the app: `LOGGER::info(...)`, `LOGGER::with_level(...)`, etc. No instance to construct or inject. |
| Formatter/writer | `Logger` | Holds the current level, format string, timestamp format and color setting, and actually writes a `LogInfo` to stdout/stderr. One instance lives inside the background task; you normally never construct one yourself. |
| Severity | `LogLevel` | The console writer compares each entry with its configured minimum. Custom receivers can implement their own filtering. |
| Transport | `LogCommand` over a `broadcast::channel` | Receivers see log entries, formatting commands and `SetEnable` notifications. The public console-sink toggles update an atomic flag directly. |

## Quick start

```rust
use asp_dot_rust::logging::{LOGGER, LogLevel};

#[tokio::main]
async fn main() {
    LOGGER::info("Starting up");
    LOGGER::with_level(LogLevel::Warn);
    LOGGER::warn("Cache miss, falling back to DB");
}
```

The console sink is enabled by default. If the first call comes from outside Tokio (for example, from `ApplicationBuilder::new()`), the logger prints a warning. The next log call inside a runtime starts the console task automatically. It can also start again after its previous runtime shuts down. Each new task starts with the default formatting and receives commands from the time it subscribes. Apply console settings inside the runtime that will write the logs.

## Log levels

| Level | Ordinal | Notes |
| ----- | ------- | ----- |
| `Verbose` | 0 | Lowest severity. |
| `Trace` | 1 | |
| `Debug` | 2 | The console writer suppresses this level in builds without debug assertions. Custom receivers still receive it. |
| `Info` | 3 | **Default configured level.** |
| `Warn` | 4 | |
| `Error` | 5 | Written to stderr instead of stdout. |
| `None` | 6 | As a console threshold it filters out `Verbose` through `Error`. An explicit `LOGGER::log(LogLevel::None, ...)` still meets that threshold. |

## Configuring output

```rust
use asp_dot_rust::logging::{LOGGER, LogLevel};

LOGGER::with_level(LogLevel::Debug);
LOGGER::with_format("[{level}] {timestamp} {message}".to_string()); // current default
LOGGER::with_time_format("%Y-%m-%dT%H:%M:%S%.3f");
LOGGER::with_color_output(false); // e.g. when writing to a file/non-TTY
```

- `LogInfo.timestamp` is a UTC instant of type `asp_dot_rust::third_party::time::UtcDateTime`. Use `entry.timestamp.unix_timestamp()` for Unix seconds.
- The default timestamp format is `%Y-%m-%d %H:%M:%S`. The console accepts `time`'s strftime directives plus `%.3f` for a decimal point and three millisecond digits. The example above prints `2026-10-04T12:00:00.123`. An invalid or unsupported directive leaves the previous format in effect.
- `with_format` only recognizes three placeholders: `{level}`, `{timestamp}`,
  `{message}`. Anything else in the string (including `{requestid}` /
  `{connectionid}`, which existed in an earlier version) is treated as
  literal text and printed as-is.
- The console task processes commands in channel order. Concurrent producers may interleave entries and configuration changes. A receiver that falls behind can miss commands.

## Enabling / disabling

```rust
LOGGER::disable(); // stop sending any further log messages
LOGGER::enable();  // resume logging
```

`disable()`/`enable()` control the logger globally and process-wide (not
per-request). They are safe to call multiple times and to toggle
repeatedly; logging resumes correctly after a prior `disable()`.

## Built-in request logging

Requests that finish the middleware pipeline produce an Info access log with the remote address, method, HTTP version, response status, URI and elapsed time. A request that the framework refuses for its `Host`, header size or declared body length (400, 431 or 413) logs a warning and returns before reaching this pipeline. A 503 from the [concurrent request limit](./hyper_server.md) also bypasses the pipeline and its access log. A connection that fails because its client disconnects, breaks the protocol or reads too slowly is logged at the Debug level with the client address.

```txt
[INF] 2026-10-04 12:00:00 127.0.0.1:51514 GET HTTP/1.1 200 OK /users/42 in 1.230 ms
```

An `AspError` that reaches the HTTP listener produces an error log with the request
identifiers, unless it carries a response from `with_error_response` and the response
has not started. Such an error is handled: the listener sends that response and
does not log it. For an unhandled error, set
`RUST_LIB_BACKTRACE=1` before starting the process to include the backtrace
captured when the `AspError` was created. With `?` converting a different
error type, this is the conversion point. Backtraces stay in the server log.

With `panic = "unwind"`, the server catches a handler or middleware panic
and logs an error with the request identifiers, source location, and backtrace.
It sends HTTP 500 if the headers are still pending or aborts the stream if
the headers were already sent.

```txt
[ERR] 2026-10-04 12:00:00 Request <connection_id>:<request_id>, Unhandled panic at <file>:<line>:<column> (thread <name>): ...
Backtrace:
...
```

The server captures the backtrace at the panic site without requiring
`RUST_BACKTRACE`. A panic outside a request goes to the previous panic hook.
Both `AspError` and panic logs omit backtrace capture, error conversion,
panic hook and standard future polling frames. They number the remaining
frames from zero, preserve source locations and middleware calls, and stop
at `HandleError::run` when that frame is available.

With `panic = "abort"`, Rust runs the process's existing panic hook before
terminating the process. The server leaves that hook in place.

`HttpContext::request.request_id` (`Ulid`, one per request) and
`.connection_id` (`Ulid`, shared by every request on the same keep-alive
connection) are available to middleware and handlers. The built-in error and
panic logs include both identifiers.

## Writing your own log sink

To send logs somewhere other than (or in addition to) the console — a
file, a log collector, etc. — subscribe your own receiver instead of (or
alongside) the built-in console sink:

```rust
use asp_dot_rust::logging::{LOGGER, LogCommand};
use tokio::sync::broadcast::error::RecvError;

LOGGER::disable_default_logger(); // stop the built-in console sink, keep sending log commands
let mut rx = LOGGER::spawn_log_receiver();

tokio::spawn(async move {
    loop {
        match rx.recv().await {
            Ok(LogCommand::Log(entry)) => eprintln!("{}", entry.message),
            Ok(_) => continue,
            Err(RecvError::Lagged(count)) => eprintln!("Skipped {count} log commands"),
            Err(RecvError::Closed) => break,
        }
    }
});
```

`enable_default_logger()` turns the built-in console sink back on.

## Known limitations

- No structured logging — every entry is a single formatted `String`;
  there is no key/value or JSON output mode.
- The console level applies process-wide. A custom receiver receives entries at all levels while publishing is enabled.
- The built-in access-log line does not include `request_id`/`connection_id`
  (see above) — only the error and panic lines do.
- The console task writes in the background. The Tokio runtime writes the queued entries when it shuts
  down, for example when `main` returns after a [shutdown](./dependency_injection.md#stopping-the-application) or panics.
  `std::process::exit` and a panic in a build with `panic = "abort"` end the process without that step,
  so the last entries can be missing.
- `disable_default_logger()` updates the console flag immediately. The console task checks it after waking to receive a command. A write already in progress can finish.
- No file rotation or file output built in — plug in your own sink (see
  above) if you need that.

## API summary

| Method | Description |
| ------ | ----------- |
| `LOGGER::trace/debug/info/warn/error/verbose(message)` | Log a message at the given level (non-blocking). |
| `LOGGER::log(level, message)` | Same, with an explicit `LogLevel`. |
| `LOGGER::with_level(level)` | Set the minimum level for the console sink. |
| `LOGGER::with_format(format)` | Set the output format string (`{level}`, `{timestamp}`, `{message}`). |
| `LOGGER::with_time_format(format)` | Set the UTC timestamp format for the console. [Supported syntax](#configuring-output) |
| `LOGGER::with_color_output(bool)` | Enable/disable ANSI-colored level tags. |
| `LOGGER::enable()` / `disable()` | Resume/stop sending log messages process-wide. |
| `LOGGER::enable_default_logger()` / `disable_default_logger()` | Turn the built-in console sink on/off without affecting `LOGGER::log`/`enable`/`disable`. |
| `LOGGER::spawn_log_receiver()` | Get a `LogReceiver` (`broadcast::Receiver<LogCommand>`) to build a custom sink. |
| `LOGGER::is_running()` | Check whether log publishing is enabled process-wide. |
| `LOGGER::set_logger_capacity(n)` | Set the broadcast channel capacity before the first logger call creates it. The default is 4096. Zero is raised to 1. |
