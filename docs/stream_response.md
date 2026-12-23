# Stream Response

A response is written to the connection in one of two ways.

## Complete response

Return an action result such as `results::ok(body)` to send a buffered controller response. The router clears `response.body` before the result writes its body. Middleware can set the status and body itself when it handles a request, or modify the buffered response after `next_async` returns. At completion the framework sends `Content-Length` and writes the buffer in chunks of up to 64 KiB. For 1xx, 204 and 304 it removes `Content-Length` and skips the body.

```rust
#[get("/")]
pub async fn index(&mut self) -> impl ActionResult {
    results::ok("<html><body>Hello world</body></html>")
}
```

An action returning `impl ActionResult` should own its result data. To borrow from a controller, use a shared receiver and declare the borrow explicitly, for example `fn label(&self) -> Box<dyn ActionResult + '_>`. The framework writes that result while the controller is alive. An action taking `&mut self` can return owned data or write directly to the response.

If you set `response.body` yourself, set a status that allows a body and omit the return type. The router preserves the status, headers and buffered bytes. An untouched response defaults to **204 No Content**.

```rust
#[get("/manual")]
pub fn manual(&mut self) {
    use asp_dot_rust::third_party::http::StatusCode;
    let response = &mut self.http_context.response;
    response.status_code = StatusCode::OK;
    response.body = b"Hello".to_vec();
}
```

## Streamed response

Call `write_async` on `http_context.response`. It takes anything that is `AsRef<[u8]>` (`&[u8]`, `&str`, `Vec<u8>`, `String`). `write_bytes_async` takes `Vec<u8>`, `String`, `&'static str` or `Bytes` without copying.

```rust
#[get("/stream")]
pub async fn stream(&mut self) {
    use asp_dot_rust::http_context::HttpHeaderExt;
    self.http_context.response.headers.insert_str("Content-Type", "text/plain");
    for part in ["one\n", "two\n"] {
        if self.http_context.response.write_async(part).await.is_err() {
            break; // the client is gone
        }
    }
}
```

The framework completes the stream when the middleware pipeline ends. You can omit the return type or write `-> ()` in both sync and async actions.

## ASP.NET style API

| ASP.RS | ASP.NET Core |
| --- | --- |
| `response.has_started()` | `Response.HasStarted` |
| `response.start_async()` | `Response.StartAsync()` |
| `response.write_async(bytes)` | `Response.WriteAsync(text)` / `Response.Body.WriteAsync(bytes)` |
| `response.complete_async()` | `Response.CompleteAsync()` |
| `http_context.abort()` | `HttpContext.Abort()` |
| `http_context.request_aborted` | `HttpContext.RequestAborted` |

## Rules

- The first `write_async` (or `start_async`) sends the status and headers. Changes after that are ignored.
- A status that is still the default (204) is sent as 200 when you stream.
- No `Content-Length` is added when streaming, the body is chunked (HTTP/1.1) unless you set the header yourself.
- `write_async` waits when the client is slow. It returns an error when the client has disconnected or has [stopped reading](./hyper_server.md#connection-and-request-handling) for too long.
- To append text after streamed bytes, declare `-> impl ActionResult` and return `results::ok("tail")`. The router clears the action’s buffer, writes the result, and flushes the remaining bytes at pipeline completion. If the action calls `complete_async()` first, the router skips the returned result.
- `complete_async` writes the head and `response.body` and ends the stream now, instead of when the pipeline ends.
- `CompressionMiddleware` skips a response that is already streamed.
- A streaming response keeps its [request slot](./hyper_server.md) until both the middleware and response body finish. A disconnect starts the [cleanup deadline](./hyper_server.md#client-disconnects), even after the last byte.
- When `use_request_timeout()` is enabled and the [action timeout](./hyper_server.md#action-timeouts) expires, the middleware returns HTTP 408 before the headers are sent and breaks the stream afterward.
- With `panic = "unwind"`, a panic returns HTTP 500 before the headers are sent and breaks the stream afterward. With `panic = "abort"`, a panic terminates the process.
- Before the response starts, both the timeout and panic handlers replace the buffered body with a plain-text error and set `Cache-Control: no-store`. They remove stale headers such as `Content-Encoding`, `Content-Range`, `ETag` and `Location`.
- `http_context.abort()` signals [request cancellation](./middleware.md#request-cancellation) and breaks the stream. Before the first write it ends the request without sending headers.
