# HTTP client

`HttpClientFactory` creates clients that send requests to other servers, like `IHttpClientFactory` in ASP.NET Core. Enable the `http_client` feature in `Cargo.toml`. The `full` feature does not include it.

```toml
[dependencies]
asp_dot_rust = { version = "0.3.5", features = ["http_client"] }
```

## Named clients

Register a client under a name, then create it where you need it. All clients with the same name share their connections.

```rust
use asp_dot_rust::{prelude::*, services::http_client::HttpClientFactory, third_party::http::{HeaderValue, header}};

builder.add_named_http_client("github", |client| {
    client.base_address = Some("https://api.github.com/".into());
    client.default_request_headers.insert(header::USER_AGENT, HeaderValue::from_static("my-app"));
});
```

```rust
#[derive(DependencyInjectableService)]
struct GitHub {
    clients: Serv<HttpClientFactory>,
}

impl GitHub {
    async fn repository(&self, name: &str) -> AspResult<Repository> {
        let client = self.clients.create_client("github");
        Ok(client.get_from_json_async(format!("repos/{name}")).await?)
    }
}
```

`builder.add_http_client()` registers the factory alone. A name without options gives a client with the default options.

Creating a client is cheap, and you can also keep one. It sees changes of its options in a TOML file only when you create it again.

## Options

The options can come from a TOML file. Changes in code apply after it.

```toml
[http_clients.github]
base_address = "https://api.github.com/"
default_request_headers = { User-Agent = "my-app" }
timeout = 10
```

| Option | Default | Meaning |
| --- | --- | --- |
| `base_address` | none | The start of relative request addresses. With `https://host/v1/`, `items` becomes `/v1/items`. Without the last slash it becomes `/items`, and an address that starts with a slash always replaces the path. |
| `default_request_headers` | none | Headers for requests that do not set them. |
| `timeout` | 100 | Seconds for a whole request, including redirects and the response body. Zero disables it, for example for event streams. |
| `allow_auto_redirect` | `true` | Follow redirects, except from HTTPS to HTTP. |
| `max_automatic_redirections` | 50 | After that many redirects, you get the redirect response itself. |
| `max_response_content_buffer_size` | 2 GiB | The largest body that `read_as_...`, `get_string_async` and `get_from_json_async` accept, in bytes. Lower it for servers that you do not trust. |
| `handler_lifetime` | 120 | Seconds until new requests use new connections, so that a changed DNS entry takes effect. Zero keeps the connections. |
| `root_certificates` | none | A PEM file with certificates to trust besides those of the operating system, for example of a company. |

## Requests

| Method | Result |
| --- | --- |
| `get_async`, `delete_async` | The response |
| `post_async`, `put_async`, `patch_async` | The response. The content is a string, bytes, or an `HttpContent`. |
| `post_as_json_async`, `put_as_json_async` | The response. The content is any `Serialize` type. |
| `get_string_async`, `get_from_json_async` | The body of a 2xx response |
| `send_async(HttpRequestMessage)` | The response to a request with its own method and headers |

A response with an error status is still a response. Call `ensure_success_status_code()` to turn any status but 2xx into an error.

```rust
use asp_dot_rust::{services::http_client::HttpRequestMessage, third_party::http::{HeaderValue, Method, header}};

let mut request = HttpRequestMessage::new(Method::POST, "repos/a/b/issues").with_content(r#"{"title":"Bug"}"#);
request.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
let response = client.send_async(request).await?.ensure_success_status_code()?;
let text = response.read_as_string_async().await?;
```

The response arrives when its headers do. Read a large or endless body in parts:

```rust
let mut response = client.get_async("export").await?;
while let Some(chunk) = response.read_chunk_async().await? {
    file.write_all(&chunk).await?;
}
```

Dropping the future or the response cancels the request. When a client disconnects, an action that still waits is dropped after `HyperConfig.disconnect_timeout`. To cancel at once, wait for `ctx.request_aborted` in `tokio::select!` as well.

## Errors

The methods return `HttpRequestError`, which converts into `AspError`. Its message names the server but not the path or query, which can contain a secret.

## Security

- The operating system verifies the certificates of HTTPS servers.
- A redirect to another server does not get `Authorization`, `Cookie`, or the default headers of the client except `User-Agent`, `Accept` and `Accept-Language`. When you put an API key into another header of a single request, mark its value with `HeaderValue::set_sensitive(true)` to hold it back too.
- Addresses from users can point into your own network. Check them before you send a request.

## Known limitations

- The request content is held in memory.
- Proxies, cookies and compressed responses are not handled.
- There are no message handlers for retries and the like. Wrap the client in a service of your own.
