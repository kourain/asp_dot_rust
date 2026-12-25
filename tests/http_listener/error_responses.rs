use super::{body_of, header_of, ports::free_port, raw_request, start, status_of};
use asp_dot_rust::configuration::RateLimitConfiguration;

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
