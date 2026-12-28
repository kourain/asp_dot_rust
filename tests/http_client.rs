//! `HttpClientFactory` and its clients, against servers of this framework.
#![cfg(feature = "http_client")]
mod ports;

use asp_dot_rust::{
    Application, ApplicationBuilder,
    dependency_injection::{DependencyInjectableService, Serv},
    http_context::HttpContext,
    logging::LOGGER,
    macros::DependencyInjectableService,
    services::http_client::{HttpClient, HttpClientFactory, HttpClientOptions, HttpRequestError, HttpRequestMessage},
};
use http::{HeaderValue, Method, StatusCode, header};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

#[derive(DependencyInjectableService)]
struct GitHub {
    clients: Serv<HttpClientFactory>,
}

/// Builds the application that sends requests. It does not run.
async fn factory(configure: impl FnOnce(&mut ApplicationBuilder)) -> Arc<HttpClientFactory> {
    LOGGER::disable();
    let mut builder = ApplicationBuilder::new("client");
    builder.add_http_client();
    configure(&mut builder);
    GitHub::inject(&builder.build().service_provider).await.clients.unwrap()
}

async fn client(configure: impl Fn(&mut HttpClientOptions) + Send + Sync + 'static) -> HttpClient {
    factory(|builder| _ = builder.add_named_http_client("test", configure)).await.create_client("test")
}

async fn serve(configure: impl FnOnce(&mut ApplicationBuilder), setup: impl FnOnce(&mut Application)) -> u16 {
    LOGGER::disable();
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("server");
    builder.with_loopback_ip().with_http_port(port);
    configure(&mut builder);
    let mut app = builder.build();
    setup(&mut app);
    tokio::spawn(app.run());
    while tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    port
}

fn text(ctx: &mut HttpContext, body: impl Into<Vec<u8>>) {
    ctx.response.status_code = StatusCode::OK;
    ctx.response.body = body.into();
}

/// Describes the request it gets. `/to?<status>&<location>` redirects.
async fn echo(ctx: &mut HttpContext) {
    let query = ctx.request.query_string().to_owned();
    if ctx.request.raw_path() == "/to" {
        let (status, location) = query.split_once('&').unwrap();
        ctx.response.status_code = status.parse().unwrap();
        ctx.response.headers.insert(header::LOCATION, location.parse().unwrap());
        return;
    }
    let body = ctx.request.body.read_to_end().await.unwrap().to_vec();
    let header = |name: &str| ctx.request.headers.get(name).map(|value| value.to_str().unwrap().to_owned());
    let seen = json!({
        "method": ctx.request.method.as_str(), "path": ctx.request.raw_path(), "query": query, "body": String::from_utf8(body).unwrap(),
        "type": header("content-type"), "agent": header("user-agent"), "key": header("x-key"), "auth": header("authorization"),
        "client": ctx.request.client_socket_addr.port(), "version": format!("{:?}", ctx.request.http_version),
    });
    text(ctx, seen.to_string());
}

async fn echo_server() -> u16 {
    serve(|_| {}, |app| _ = app.map("/{*path}", echo)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_named_client_adds_its_address_and_headers() {
    let port = echo_server().await;
    let client = client(move |options| {
        options.base_address = Some(format!("http://127.0.0.1:{port}/v1/"));
        options.default_request_headers.insert(header::USER_AGENT, HeaderValue::from_static("tests"));
        options.default_request_headers.insert("x-key", HeaderValue::from_static("default"));
    })
    .await;

    let seen: Value = client.get_from_json_async("repos/a b?q=1#top").await.unwrap();
    assert_eq!((&seen["method"], &seen["path"], &seen["query"]), (&json!("GET"), &json!("/v1/repos/a%20b"), &json!("q=1")));
    assert_eq!((&seen["agent"], &seen["key"], &seen["type"]), (&json!("tests"), &json!("default"), &Value::Null));
    let seen: Value = client.get_from_json_async("/root").await.unwrap();
    assert_eq!(seen["path"], "/root");
    let seen: Value = client.get_from_json_async(format!("http://127.0.0.1:{port}/absolute")).await.unwrap();
    assert_eq!(seen["path"], "/absolute");

    let seen: Value = client.post_as_json_async("items", &json!({"a": 1})).await.unwrap().read_from_json_async().await.unwrap();
    assert_eq!((&seen["method"], &seen["body"], &seen["type"]), (&json!("POST"), &json!("{\"a\":1}"), &json!("application/json")));
    let mut request = HttpRequestMessage::new(Method::PATCH, "items").with_content("tệp");
    request.headers.insert("x-key", HeaderValue::from_static("own"));
    let seen: Value = client.send_async(request).await.unwrap().read_from_json_async().await.unwrap();
    assert_eq!((&seen["key"], &seen["body"], &seen["type"]), (&json!("own"), &json!("tệp"), &json!("text/plain; charset=utf-8")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn options_come_from_a_file_and_then_from_code() {
    let port = echo_server().await;
    let file = std::env::temp_dir().join(format!("asp-http-clients-{}.toml", uuid::Uuid::now_v7()));
    let section = |name: &str| format!("[http_clients.{name}]\nbase_address = \"http://127.0.0.1:{port}/{name}/\"\ndefault_request_headers = {{ X-Key = \"file\", User-Agent = \"file\" }}\n");
    std::fs::write(&file, section("one") + &section("two")).unwrap();
    let factory = factory(|builder| {
        builder.configuration.add_toml_file(&file, false);
        builder.add_named_http_client("two", |options| _ = options.default_request_headers.insert("x-key", HeaderValue::from_static("code")));
    })
    .await;
    std::fs::remove_file(&file).unwrap();
    for (name, key) in [("one", "file"), ("two", "code")] {
        let seen: Value = factory.create_client(name).get_from_json_async("x").await.unwrap();
        assert_eq!((&seen["path"], &seen["key"], &seen["agent"]), (&json!(format!("/{name}/x")), &json!(key), &json!("file")));
    }
    // A name without options gets the defaults.
    let seen: Value = factory.create_client("three").get_from_json_async(format!("http://127.0.0.1:{port}/x")).await.unwrap();
    assert_eq!(seen["key"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connections_are_shared_by_name_and_replaced_after_the_handler_lifetime() {
    let port = echo_server().await;
    let factory = factory(|builder| {
        builder.add_named_http_client("kept", |_| {});
        builder.add_named_http_client("replaced", |options| options.handler_lifetime = 1);
    })
    .await;
    let connection = async |client: &HttpClient| {
        let seen: Value = client.get_from_json_async(format!("http://127.0.0.1:{port}/x")).await.unwrap();
        // The connection goes back to the pool in the background.
        tokio::time::sleep(Duration::from_millis(50)).await;
        seen["client"].as_u64().unwrap()
    };
    let (kept, replaced) = (factory.create_client("kept"), factory.create_client("replaced"));
    let (first_kept, first_replaced) = (connection(&kept).await, connection(&replaced).await);
    assert_ne!(first_kept, first_replaced);
    assert_eq!(connection(&factory.create_client("kept")).await, first_kept);
    assert_eq!(connection(&replaced).await, first_replaced);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(connection(&kept).await, first_kept);
    // The same client moves on.
    assert_ne!(connection(&replaced).await, first_replaced);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_timeout_covers_the_headers_and_the_body() {
    let port = serve(
        |_| {},
        |app| {
            app.map("/headers", async |_| tokio::time::sleep(Duration::from_secs(60)).await);
            app.map("/body", async |ctx| {
                ctx.response.write_async("first").await.unwrap();
                tokio::time::sleep(Duration::from_secs(60)).await;
            });
            app.map("/late", async |ctx| {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                text(ctx, "late");
            });
        },
    )
    .await;
    let address = move |options: &mut HttpClientOptions| options.base_address = Some(format!("http://127.0.0.1:{port}"));
    let limited = client(move |options| {
        address(options);
        options.timeout = 1;
    })
    .await;
    assert!(matches!(limited.get_async("/headers").await, Err(HttpRequestError::Timeout { .. })));
    let mut response = limited.get_async("/body").await.unwrap();
    assert_eq!(response.read_chunk_async().await.unwrap().unwrap(), "first");
    assert!(matches!(response.read_chunk_async().await, Err(HttpRequestError::Timeout { .. })));

    let unlimited = client(move |options| {
        address(options);
        options.timeout = 0;
    })
    .await;
    assert_eq!(unlimited.get_string_async("/late").await.unwrap(), "late");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redirects_are_followed_without_leaking_credentials() {
    let (port, other) = (echo_server().await, echo_server().await);
    let base = move |options: &mut HttpClientOptions| {
        options.base_address = Some(format!("http://127.0.0.1:{port}"));
        options.default_request_headers.insert("x-key", HeaderValue::from_static("secret"));
        options.default_request_headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer secret"));
        options.default_request_headers.insert(header::USER_AGENT, HeaderValue::from_static("tests"));
    };
    let client = client(base).await;
    for (status, method, body) in [(301, "GET", ""), (302, "GET", ""), (303, "GET", ""), (307, "POST", "text"), (308, "POST", "text")] {
        let response = client.post_async(format!("/to?{status}&next?a=1"), "text").await.unwrap();
        assert_eq!(response.request_uri(), format!("http://127.0.0.1:{port}/next?a=1"));
        let seen: Value = response.read_from_json_async().await.unwrap();
        assert_eq!((&seen["method"], &seen["body"]), (&json!(method), &json!(body)), "{status}");
        assert_eq!(seen["type"].is_null(), body.is_empty(), "{status}");
        assert_eq!((&seen["key"], &seen["auth"]), (&json!("secret"), &json!("Bearer secret")), "{status}");
    }
    let seen: Value = client.get_from_json_async(format!("/to?302&http://127.0.0.1:{other}/next")).await.unwrap();
    assert_eq!((&seen["key"], &seen["auth"], &seen["agent"]), (&Value::Null, &Value::Null, &json!("tests")));
    // A header of the request itself goes along, unless it is marked.
    for sensitive in [false, true] {
        let mut request = HttpRequestMessage::new(Method::GET, format!("http://127.0.0.1:{port}/to?302&http://127.0.0.1:{other}/next"));
        let mut key = HeaderValue::from_static("own");
        key.set_sensitive(sensitive);
        request.headers.insert("x-key", key);
        let seen: Value = self::client(|_| {}).await.send_async(request).await.unwrap().read_from_json_async().await.unwrap();
        assert_eq!(seen["key"].is_null(), sensitive);
    }
    assert!(matches!(client.get_async("/to?302&file:///etc/passwd").await, Err(HttpRequestError::InvalidAddress(_))));

    let limited = self::client(move |options| {
        base(options);
        options.max_automatic_redirections = 1;
    })
    .await;
    assert_eq!(limited.get_async("/to?302&/end").await.unwrap().status_code, 200);
    let endless = serve(|_| {}, |app| _ = app.map("/loop", async |ctx| {
        ctx.response.status_code = StatusCode::FOUND;
        ctx.response.headers.insert(header::LOCATION, HeaderValue::from_static("/loop"));
    }))
    .await;
    assert_eq!(limited.get_async(format!("http://127.0.0.1:{endless}/loop")).await.unwrap().status_code, 302);
    let off = self::client(move |options| {
        base(options);
        options.allow_auto_redirect = false;
    })
    .await;
    assert_eq!(off.get_async("/to?302&/end").await.unwrap().status_code, 302);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_body_is_read_whole_within_its_limit_or_in_parts() {
    const SIZE: usize = 300_000;
    let port = serve(
        |_| {},
        |app| {
            app.map("/length", async |ctx| text(ctx, vec![b'x'; SIZE]));
            app.map("/chunked", async |ctx| {
                for _ in 0..SIZE / 1000 {
                    if ctx.response.write_async([b'x'; 1000]).await.is_err() {
                        return;
                    }
                }
            });
            app.map("/bytes", async |ctx| text(ctx, vec![0xff]));
        },
    )
    .await;
    let client = async |limit: usize| {
        client(move |options| {
            options.base_address = Some(format!("http://127.0.0.1:{port}"));
            options.max_response_content_buffer_size = limit;
        })
        .await
    };
    let (exact, small) = (client(SIZE).await, client(SIZE - 1).await);
    for path in ["/length", "/chunked"] {
        assert_eq!(exact.get_async(path).await.unwrap().read_as_bytes_async().await.unwrap().len(), SIZE, "{path}");
        assert!(matches!(small.get_string_async(path).await, Err(HttpRequestError::ResponseTooLarge { .. })), "{path}");
        let mut response = small.get_async(path).await.unwrap();
        let mut size = 0;
        while let Some(chunk) = response.read_chunk_async().await.unwrap() {
            size += chunk.len();
        }
        assert_eq!(size, SIZE, "{path}");
    }
    let head = small.send_async(HttpRequestMessage::new(Method::HEAD, "/length")).await.unwrap();
    assert_eq!(head.headers[header::CONTENT_LENGTH], SIZE.to_string());
    assert!(head.read_as_bytes_async().await.unwrap().is_empty());
    assert!(matches!(small.get_string_async("/bytes").await, Err(HttpRequestError::InvalidContent(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn errors_name_the_server_but_not_the_whole_address() {
    let port = serve(|_| {}, |_| {}).await;
    let client = client(|_| {}).await;
    let error = client.get_string_async(format!("http://user:hunter2@127.0.0.1:{port}/x?token=hunter2")).await.unwrap_err();
    assert_eq!(error.to_string(), format!("http://127.0.0.1:{port} answered 404 Not Found"));
    let closed = ports::free_port();
    let error = client.get_async(format!("http://127.0.0.1:{closed}/x?token=hunter2")).await.err().unwrap().to_string();
    assert!(error.starts_with(&format!("the request to http://127.0.0.1:{closed} failed: ")) && !error.contains("hunter2"), "{error}");
    for (address, expected) in [("/x", "needs a client with a base_address"), ("ftp://a/x", "`ftp` is not supported"), ("http://", "empty host")] {
        let error = client.get_async(address).await.err().unwrap().to_string();
        assert!(error.contains(expected), "{address}: {error}");
    }
    let wrong = self::client(|options| options.root_certificates = Some("missing.pem".into())).await;
    let error = wrong.get_async("http://127.0.0.1/").await.err().unwrap().to_string();
    assert!(error.contains("missing.pem"), "{error}");
}

#[cfg(feature = "https")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn https_verifies_the_server_and_uses_http2() {
    const CERTIFICATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_cert.pem");
    const KEY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/localhost_key.pem");
    let https = ports::free_port();
    let http = serve(|builder| _ = builder.with_https_port(https, CERTIFICATE, KEY), |app| _ = app.map("/{*path}", echo)).await;
    let address = format!("https://localhost:{https}");

    let trusting = client(|options| options.root_certificates = Some(CERTIFICATE.into())).await;
    let seen: Value = trusting.get_from_json_async(format!("{address}/x")).await.unwrap();
    assert_eq!((&seen["path"], &seen["version"]), (&json!("/x"), &json!("HTTP/2.0")));
    let seen: Value = trusting.get_from_json_async(format!("http://127.0.0.1:{http}/x")).await.unwrap();
    assert_eq!(seen["version"], "HTTP/1.1");
    // The encrypted request must not continue in the clear.
    assert_eq!(trusting.get_async(format!("{address}/to?302&http://127.0.0.1:{http}/x")).await.unwrap().status_code, 302);

    let error = client(|_| {}).await.get_async(format!("{address}/x")).await.err().unwrap();
    assert!(matches!(error, HttpRequestError::Transport { .. }), "{error}");
    assert!(trusting.get_async(format!("https://127.0.0.1:{https}/x")).await.is_err(), "the certificate is for localhost only");
}
