//! Endpoints registered with `Application::map`, `map_get` and the similar methods.
mod ports;

use asp_dot_rust::{
    Application, ApplicationBuilder, AspResult,
    http_context::{HttpContext, HttpHeaderExt},
    logging::LOGGER,
    services::routing::{ACTION_TIMEOUT_ATTRIBUTE, MAX_BODY_SIZE_ATTRIBUTE},
    third_party::http::StatusCode,
};
use std::{
    collections::BTreeSet,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};

#[cfg(feature = "controller")]
mod shared {
    use asp_dot_rust::{api_controller, prelude::*};

    api_controller!(pub SharedController {});

    #[controller_route("shared")]
    #[controller_inject]
    impl SharedController {
        fn new(http_context: HttpContext) -> Self {
            Self { http_context }
        }

        #[get("/{id}")]
        fn find(&self, id: FromRoute<u32>) -> impl ActionResult {
            results::ok(format!("controller {}", *id))
        }
    }
}

fn build() -> (Application, u16) {
    LOGGER::disable();
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("map_endpoints");
    builder.with_loopback_ip().with_http_port(port);
    #[cfg(feature = "controller")]
    builder.add_controllers();
    (builder.build(), port)
}

async fn start(setup: impl FnOnce(&mut Application)) -> u16 {
    let (mut app, port) = build();
    setup(&mut app);
    tokio::spawn(app.run());
    while TcpStream::connect(("127.0.0.1", port)).await.is_err() {
        sleep(Duration::from_millis(10)).await;
    }
    port
}

struct Reply {
    status: u16,
    head: String,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().filter_map(|line| line.split_once(": ")).find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value)
    }

    fn allow(&self) -> BTreeSet<&str> {
        self.header("allow").unwrap_or_default().split(", ").collect()
    }
}

/// `request` is the method and the target, such as `GET /items`.
async fn send(port: u16, request: &str, body: &str) -> Reply {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let message = format!("{request} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    socket.write_all(message.as_bytes()).await.unwrap();
    let mut reply = String::new();
    timeout(Duration::from_secs(10), socket.read_to_string(&mut reply)).await.expect("no response").unwrap();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    Reply { status: head[9..12].parse().unwrap(), head: head.to_owned(), body: body.to_owned() }
}

async fn echo(ctx: &mut HttpContext) {
    let id = ctx.request.route_values().get("id").map(|id| id.value.as_str()).unwrap_or("-");
    let body = format!("{} {id}", ctx.request.method);
    ctx.response.status_code = StatusCode::OK;
    ctx.response.body = body.into_bytes();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_method_of_a_path_has_its_own_endpoint() {
    let port = start(|app| {
        app.map_get("/items/{id}", echo);
        app.map_post("/items/{id}", async |ctx| ctx.response.status_code = StatusCode::CREATED);
        app.map_methods("items/{id}/", ["put", "QUERY"], echo);
    })
    .await;

    for (method, status, body) in [("GET", 200, "GET 7"), ("POST", 201, ""), ("PUT", 200, "PUT 7"), ("QUERY", 200, "QUERY 7")] {
        let reply = send(port, &format!("{method} /items/7"), "").await;
        assert_eq!((reply.status, reply.body.as_str()), (status, body), "{method}");
    }

    // GET answers HEAD without the body.
    let reply = send(port, "HEAD /items/7", "").await;
    assert_eq!((reply.status, reply.header("content-length"), reply.body.as_str()), (200, Some("6"), ""), "{}", reply.head);

    let reply = send(port, "DELETE /items/7", "").await;
    assert_eq!((reply.status, reply.allow()), (405, BTreeSet::from(["GET", "POST", "PUT", "QUERY"])));
    assert_eq!(send(port, "GET /items", "").await.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chain_maps_one_endpoint_after_another() {
    let port = start(|app| {
        app.map_get("/get", echo).map_post("/post", echo).map_put("/put", echo).map_patch("/patch", echo).map_delete("/delete", echo).map("/any", echo);
    })
    .await;

    let methods = ["GET", "POST", "PUT", "PATCH", "DELETE"];
    for own in methods {
        for method in methods {
            let reply = send(port, &format!("{method} /{}", own.to_lowercase()), "").await;
            if method == own {
                assert_eq!((reply.status, reply.body), (200, format!("{method} -")));
            } else {
                assert_eq!((reply.status, reply.allow()), (405, BTreeSet::from([own])), "{method} {own}");
            }
        }
        assert_eq!(send(port, &format!("{own} /any"), "").await.body, format!("{own} -"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn middleware_reads_the_metadata_of_the_matched_endpoint() {
    let port = start(|app| {
        app.Use(async |ctx, next| -> AspResult {
            let metadata = ctx.get_endpoint().map(|endpoint| &endpoint.metadata);
            let seen = metadata.map(|values| format!("{:?} {:?} {}", values.get::<&str>("role"), values.get::<u8>("level"), values.len()));
            ctx.response.headers.insert_str("x-metadata", seen.unwrap_or_default());
            next(ctx).await
        });
        app.map_get("/one", echo)
            .with_metadata("role", "reader")
            .with_metadata("level", 1u8)
            .with_metadata("level", 2u8)
            .map_post("/one", echo)
            .with_metadata("role", "writer");
        app.map_methods("/two", ["GET", "POST"], echo).with_metadata("role", "both");
        app.map("/any", echo).with_metadata("role", "any").map("/plain", echo);
    })
    .await;

    for (request, metadata) in [
        ("GET /one", r#"Some("reader") Some(2) 2"#),
        ("HEAD /one", r#"Some("reader") Some(2) 2"#),
        ("POST /one", r#"Some("writer") None 1"#),
        ("GET /two", r#"Some("both") None 1"#),
        ("POST /two", r#"Some("both") None 1"#),
        ("DELETE /any", r#"Some("any") None 1"#),
        ("GET /plain", "None None 0"),
        ("DELETE /one", ""),
        ("GET /missing", ""),
    ] {
        assert_eq!(send(port, request, "").await.header("x-metadata"), Some(metadata), "{request}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn metadata_sets_the_limits_of_an_endpoint() {
    let port = start(|app| {
        app.use_request_timeout();
        app.map_post("/small", echo).with_metadata(MAX_BODY_SIZE_ATTRIBUTE, 4usize);
        app.map("/slow", async |_| sleep(Duration::from_secs(60)).await).with_metadata(ACTION_TIMEOUT_ATTRIBUTE, 1u64);
    })
    .await;

    assert_eq!(send(port, "POST /small", "1234").await.status, 200);
    assert_eq!(send(port, "POST /small", "12345").await.status, 413);
    assert_eq!(send(port, "GET /slow", "").await.status, 408);
}

#[cfg(feature = "controller")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_controller_and_a_mapped_endpoint_share_a_path() {
    let port = start(|app| _ = app.map_delete("/shared/{id}", echo)).await;

    assert_eq!(send(port, "GET /shared/7", "").await.body, "controller 7");
    assert_eq!(send(port, "DELETE /shared/7", "").await.body, "DELETE 7");
    assert_eq!(send(port, "PUT /shared/7", "").await.allow(), BTreeSet::from(["DELETE", "GET"]));
}

/// The message of the panic, and the file it points to.
fn panic_of(map: impl FnOnce(&mut Application)) -> (String, String) {
    let (mut app, _) = build();
    let file = Arc::new(Mutex::new(String::new()));
    let (seen, test) = (file.clone(), std::thread::current().id());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == test {
            *seen.lock().unwrap() = info.location().unwrap().file().to_owned();
        }
    }));
    let result = catch_unwind(AssertUnwindSafe(|| map(&mut app)));
    std::panic::set_hook(previous);
    let panic = result.expect_err("the endpoint must be refused");
    let message = panic.downcast_ref::<String>().expect("a formatted message").clone();
    (message, file.lock().unwrap().clone())
}

fn assert_refused(expected: &str, map: impl FnOnce(&mut Application)) {
    let (message, file) = panic_of(map);
    assert!(message.starts_with(expected), "{message}");
    assert_eq!(file, file!(), "{message}");
}

#[tokio::test]
async fn a_conflict_panics_where_the_endpoint_is_mapped() {
    assert_refused(r#"Duplicate route "/a", method GET"#, |app| _ = app.map_get("/a", echo).map_get("/a/", echo));
    assert_refused(r#"Duplicate route "/a", method GET"#, |app| _ = app.map_methods("/a", ["GET", "get"], echo));
    assert_refused("Failed to insert mapped endpoint /a: ", |app| _ = app.map("/a", echo).map_get("/a", echo));
    assert_refused("Failed to insert mapped endpoint /a: ", |app| _ = app.map_get("/a", echo).map("/a", echo));
    assert_refused("Failed to insert mapped endpoint /{name}: ", |app| _ = app.map_get("/{id}", echo).map_post("/{name}", echo));
    assert_refused("Mapped endpoint /a requires at least one HTTP method", |app| _ = app.map_methods("/a", Vec::<String>::new(), echo));
    assert_refused(r#"Invalid HTTP method "GE T" for mapped endpoint /a"#, |app| _ = app.map_methods("/a", ["GE T"], echo));
    #[cfg(feature = "controller")]
    assert_refused(
        r#"Duplicate route "/shared/{id}", method GET at "map_endpoints::shared::SharedController::find" and "map_endpoints::echo""#,
        |app| _ = app.map_get("/shared/{id}", echo),
    );
}
