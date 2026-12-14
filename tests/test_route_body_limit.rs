//! The request body limit of a route (`#[max_body_size]`), and the default limit (`max_request_body_size`) for the routes without it.
//! The default limit of these tests is 100 bytes.

use std::time::Duration;

use asp_dot_rust::{
    ApplicationBuilder, api_controller,
    configuration::HyperConfig,
    controller::{ActionResult, FromForm, attr, max_body_size, post, results, route},
    http_context::HttpContext,
    logging::LOGGER,
    macros::{controller_inject, controller_route},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const DEFAULT_LIMIT: usize = 100;

api_controller!(pub LimitController {});

#[controller_route]
#[controller_inject]
impl LimitController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    /// Reads the whole body, tells if the limit stopped it.
    async fn read_all(&mut self) -> &'static str {
        let body = &mut self.http_context.request.body;
        while let Some(frame) = body.frame().await {
            if let Err(error) = frame {
                let source = std::error::Error::source(&error).unwrap();
                assert!(source.is::<http_body_util::LengthLimitError>(), "{source}");
                return "limit";
            }
        }
        "ok"
    }

    #[post("/replay")]
    #[max_body_size(600)]
    pub async fn replay(&mut self) -> impl ActionResult {
        let request = &mut self.http_context.request;
        request.enable_buffering();
        let body = &mut request.body;
        assert_eq!(body.len_buffered(), Some(0));
        let prefix = body.read_exact(300).await.unwrap();
        assert_eq!(body.len_buffered(), Some(300));
        body.seek(std::io::SeekFrom::Start(0)).unwrap();
        let mut replay = [0; 600];
        assert_eq!(body.read(&mut replay).await.unwrap(), 300);
        assert_eq!(&replay[..300], prefix.as_slice());
        if request.headers.contains_key("x-prefix-only") {
            return results::ok("prefix".to_owned());
        }
        let tail = body.read_to_end().await.unwrap();
        assert_eq!(tail, vec![b'b'; 300]);
        assert_eq!(body.len_buffered(), Some(600));
        assert!(body.read_exact(0).await.unwrap().is_empty());
        let eof = body.read_exact(1).await.unwrap_err();
        assert_eq!(std::error::Error::source(&eof).unwrap().downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::UnexpectedEof);
        results::ok("complete".to_owned())
    }
    #[post("/late-buffer")]
    pub async fn late_buffer(&mut self) -> impl ActionResult {
        use std::io::SeekFrom;
        let body = &mut self.http_context.request.body;
        assert!(body.can_read());
        assert!(!body.can_write());
        assert!(body.length().is_err());
        assert!(!body.can_seek());
        assert!(body.position().is_err());
        let mut first = [0; 1];
        assert_eq!(body.read(&mut first).await.unwrap(), 1);
        assert_eq!(&first, b"a");
        assert!(body.seek(std::io::SeekFrom::Start(0)).is_err());
        body.enable_buffering();
        assert_eq!(body.position().unwrap(), 0);
        assert!(body.seek(SeekFrom::End(0)).is_err());
        assert_eq!(body.read_to_end().await.unwrap(), b"bc");
        assert!(body.is_buffered());
        assert_eq!(body.length().unwrap(), 2);
        assert_eq!(body.seek(SeekFrom::End(-1)).unwrap(), 1);
        body.enable_buffering();
        assert_eq!(body.read_to_end().await.unwrap(), b"c");
        body.seek(std::io::SeekFrom::Start(10)).unwrap();
        assert!(body.read_to_end().await.unwrap().is_empty());
        assert_eq!(body.position().unwrap(), 10);
        assert_eq!(body.seek(SeekFrom::Current(-10)).unwrap(), 0);
        assert_eq!(body.read_to_end().await.unwrap(), b"bc");
        results::ok("ok")
    }
    #[post("/small")]
    #[max_body_size(10)]
    pub async fn small(&self) -> impl ActionResult {
        results::ok("small")
    }

    // the limit may be any expression of usize, and be above the default limit
    #[max_body_size(10 * 100)]
    #[post("/big")]
    pub async fn big(&self) -> impl ActionResult {
        results::ok("big")
    }

    #[post("/default")]
    pub async fn default_limit(&self) -> impl ActionResult {
        results::ok("default")
    }

    #[post("/non_usize_limit")]
    #[attr(max_body_size = 1024i32)]
    pub async fn non_usize_limit(&self) -> impl ActionResult {
        results::ok("default")
    }

    #[route(["post", "put"], "/multi")]
    #[max_body_size(10)]
    pub async fn multi(&self) -> impl ActionResult {
        results::ok("multi")
    }

    #[post("/bind_small")]
    #[max_body_size(10)]
    pub fn bind_small(&self, value: FromForm<String>) -> impl ActionResult {
        results::ok(value.0)
    }

    #[post("/read_small")]
    #[max_body_size(10)]
    pub async fn read_small(&mut self) -> impl ActionResult {
        results::ok(self.read_all().await)
    }

    #[post("/read_default")]
    pub async fn read_default(&mut self) -> impl ActionResult {
        results::ok(self.read_all().await)
    }

    #[post("/value_small")]
    #[max_body_size(10)]
    pub async fn value_small(&self) -> impl ActionResult {
        results::ok(self.http_context.request.path().into_owned())
    }

    #[post("/value_default")]
    pub async fn value_default(&self) -> impl ActionResult {
        results::ok(self.http_context.request.path().into_owned())
    }
}

/// The limit set on the controller impl is the default of its routes, an action overrides it.
mod controller_level {
    use super::*;

    api_controller!(pub LevelController {});

    #[controller_route("level")]
    #[max_body_size(20)]
    #[controller_inject]
    impl LevelController {
        fn new(http_context: HttpContext) -> Self {
            Self { http_context }
        }

        #[post("/inherit")]
        pub async fn inherit(&self) -> impl ActionResult {
            results::ok("inherit")
        }

        #[post("/override")]
        #[max_body_size(5)]
        pub async fn override_limit(&self) -> impl ActionResult {
            results::ok("override")
        }

        // the long form of #[max_body_size(7)], the value has to be a usize here: `7` alone would be an i32, an unsuffixed number is a usize here too
        #[post("/by_attr")]
        #[attr(max_body_size = 7usize)]
        pub async fn by_attr(&self) -> impl ActionResult {
            results::ok("by_attr")
        }

        // the limit is a route attribute like any other
        #[post("/as_attribute")]
        pub async fn as_attribute(&self) -> impl ActionResult {
            results::ok(format!("{:?}", self.http_context.get_endpoint().and_then(|endpoint| endpoint.metadata.get::<usize>("max_body_size"))))
        }
    }
}

async fn start_server() -> u16 {
    LOGGER::disable();
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut builder = ApplicationBuilder::new("RouteBodyLimitTest");
    builder.with_loopback_ip().with_http_port(port);
    builder.configuration.insert(|config: &mut HyperConfig| {
        config.max_request_body_size = DEFAULT_LIMIT;
    });
    builder.add_controllers();
    tokio::spawn(builder.build().run());
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return port;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("server did not start on port {port}");
}

/// Sends a request and returns (status, body of the response).
async fn send(port: u16, method: &str, path: &str, framing: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{framing}\r\n\r\n{body}");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buffer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buffer)).await;
    let response = String::from_utf8_lossy(&buffer).to_string();
    let status = response.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    let body = response.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default();
    (status, body)
}

/// A request that declares the length of its body.
async fn post_sized(port: u16, path: &str, size: usize) -> (u16, String) {
    send(port, "POST", path, &format!("Content-Length: {size}"), &"a".repeat(size)).await
}

/// A request with a chunked body, there is no length to check before reading it.
async fn post_chunked(port: u16, path: &str, size: usize) -> (u16, String) {
    send(port, "POST", path, "Transfer-Encoding: chunked", &format!("{size:x}\r\n{}\r\n0\r\n\r\n", "a".repeat(size))).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_limit_is_used_for_the_declared_length() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/small", 10).await, (200, "small".into()));
    assert_eq!(post_sized(port, "/small", 11).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_without_limit_uses_the_default_limit() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/default", DEFAULT_LIMIT).await, (200, "default".into()));
    assert_eq!(post_sized(port, "/default", DEFAULT_LIMIT + 1).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn non_usize_route_limit_uses_the_configured_default() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/non_usize_limit", DEFAULT_LIMIT).await, (200, "default".into()));
    assert_eq!(post_sized(port, "/non_usize_limit", DEFAULT_LIMIT + 1).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_limit_can_be_above_the_default_limit() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/big", 1000).await, (200, "big".into()));
    assert_eq!(post_sized(port, "/big", 1001).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limit_applies_to_every_method_of_the_route() {
    let port = start_server().await;
    for method in ["POST", "PUT"] {
        let (status, body) = send(port, method, "/multi", "Content-Length: 10", &"a".repeat(10)).await;
        assert_eq!((status, body.as_str()), (200, "multi"), "{method}");
        let (status, _) = send(port, method, "/multi", "Content-Length: 11", &"a".repeat(11)).await;
        assert_eq!(status, 413, "{method}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_route_uses_the_default_limit() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/nothing_here", DEFAULT_LIMIT).await.0, 404);
    assert_eq!(post_sized(port, "/nothing_here", DEFAULT_LIMIT + 1).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chunked_body_is_cut_at_the_limit_of_the_route() {
    let port = start_server().await;
    assert_eq!(post_chunked(port, "/read_small", 10).await, (200, "ok".into()));
    assert_eq!(post_chunked(port, "/bind_small", 11).await.0, 413);
    assert_eq!(post_chunked(port, "/read_small", 50).await, (200, "limit".into()));
    // the same body is under the default limit of a route without its own
    assert_eq!(post_chunked(port, "/read_default", 50).await, (200, "ok".into()));
    assert_eq!(post_chunked(port, "/read_default", DEFAULT_LIMIT + 1).await, (200, "limit".into()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limit_of_the_controller_is_the_default_of_its_routes() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/level/inherit", 20).await, (200, "inherit".into()));
    assert_eq!(post_sized(port, "/level/inherit", 21).await.0, 413);
    assert_eq!(post_sized(port, "/level/as_attribute", 0).await, (200, "Some(20)".into()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn limit_of_an_action_overrides_the_one_of_the_controller() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/level/override", 5).await, (200, "override".into()));
    assert_eq!(post_sized(port, "/level/override", 6).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn max_body_size_attribute_is_the_same_as_the_short_form() {
    let port = start_server().await;
    assert_eq!(post_sized(port, "/level/by_attr", 7).await, (200, "by_attr".into()));
    assert_eq!(post_sized(port, "/level/by_attr", 8).await.0, 413);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn buffered_prefix_can_be_replayed_before_client_finishes_uploading() {
    let port = start_server().await;
    assert_eq!(send(port, "POST", "/late-buffer", "Content-Length: 3", "abc").await, (200, "ok".into()));
    let prefix = "a".repeat(300);
    let partial = send(port, "POST", "/replay", "Content-Length: 600\r\nX-Prefix-Only: yes", &prefix).await;
    assert_eq!(partial, (200, "prefix".into()));
    let full = prefix + &"b".repeat(300);
    assert_eq!(send(port, "POST", "/replay", "Content-Length: 600", &full).await, (200, "complete".into()));
}
