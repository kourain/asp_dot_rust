use super::{body_of, header_of, ports::free_port, raw_request, start, status_of};
use asp_dot_rust::configuration::{HyperConfig, RateLimitConfiguration};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const TEXT: Option<&str> = Some("text/plain; charset=utf-8");

#[tokio::test]
async fn framework_errors_name_the_type_of_their_text() {
    let port = free_port();
    start(port, |_| {}, |_| {}).await;
    for (method, path, status, body) in [
        ("GET", "/missing", 404, "Not Found"),
        ("DELETE", "/listener", 405, "Method Not Allowed"),
        ("GET", "/typed/caf%C3%A9?ulid=1", 404, "cannot parse route parameter `id` from `café`"),
        ("QUERY", "/search", 400, "Bad Request"),
        ("GET", "/fallible-controller/0", 500, "Internal Server Error"),
    ] {
        let response = raw_request(port, method, path, "").await;
        assert_eq!(status_of(&response), status, "{response}");
        assert_eq!(header_of(&response, "content-type").as_deref(), TEXT, "{response}");
        assert_eq!(body_of(&response), body, "{response}");
    }
}

#[tokio::test]
async fn a_rate_limited_request_names_the_type_of_its_text() {
    let port = free_port();
    start(port, |builder| _ = builder.configuration.insert::<RateLimitConfiguration>(|limit| limit.max_requests = 0), |app| _ = app.use_rate_limit()).await;
    let response = raw_request(port, "GET", "/listener", "").await;
    assert_eq!(status_of(&response), 429, "{response}");
    assert_eq!(header_of(&response, "content-type").as_deref(), TEXT, "{response}");
}

/// Sends a whole request and reads until the server closes the connection.
async fn exchange(port: u16, request: &str) -> String {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).await.unwrap();
    response
}

#[tokio::test]
async fn a_request_needs_exactly_one_valid_host() {
    let port = free_port();
    start(port, |_| {}, |_| {}).await;
    for host in ["localhost", "LOCALHOST:8080", "my_service.internal", "127.0.0.1", "[::1]:80", "localhost:", ""] {
        let response = exchange(port, &format!("GET /listener HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")).await;
        assert_eq!(status_of(&response), 200, "{host:?}: {response}");
    }
    for host in ["a b", "localhost/path", "user@localhost", "localhost:80a", ":80", "[::1", "a\r\nHost: a"] {
        let response = exchange(port, &format!("GET /listener HTTP/1.1\r\nHost: {host}\r\n\r\n")).await;
        assert_eq!(status_of(&response), 400, "{host:?}: {response}");
        assert_eq!(header_of(&response, "connection").as_deref(), Some("close"), "{host:?}: {response}");
    }
    assert_eq!(status_of(&exchange(port, "GET /listener HTTP/1.1\r\n\r\n").await), 400);
    assert_eq!(status_of(&exchange(port, "GET /listener HTTP/1.0\r\n\r\n").await), 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_can_read_an_early_response_while_it_still_uploads() {
    const UPLOAD: usize = 8 * 1024 * 1024;
    let port = free_port();
    start(port, |builder| _ = builder.configuration.insert::<HyperConfig>(|limits| limits.max_request_body_size = UPLOAD), |_| {}).await;
    // The first action never reads its body. The second request is refused for its length.
    for (length, status) in [(UPLOAD, 200), (UPLOAD + 1, 413)] {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let head = format!("POST /upload HTTP/1.1\r\nHost: localhost\r\nContent-Length: {length}\r\n\r\n");
        socket.write_all(head.as_bytes()).await.unwrap();
        // The server has answered long before the upload ends.
        for _ in 0..8 {
            socket.write_all(&vec![b'x'; UPLOAD / 8]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut response = String::new();
        socket.read_to_string(&mut response).await.unwrap();
        assert_eq!(status_of(&response), status, "{response}");
    }
}
