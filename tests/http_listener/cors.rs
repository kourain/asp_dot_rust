use super::{header_of, raw_request, start, status_of};
use asp_dot_rust::configuration::CorsConfiguration;

const PREFLIGHT: &str = "Origin: https://example.test\r\nAccess-Control-Request-Method: PATCH\r\nAccess-Control-Request-Headers: authorization,content-type\r\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cors_wildcard_headers_list_the_requested_headers() {
    let port = 18731;
    start(
        port,
        |builder| {
            builder.configuration.insert(|cors: &mut CorsConfiguration| {
                cors.allow_origin("https://example.test").allow_credentials();
            });
        },
        |app| {
            app.use_cors().map("/any-method", async |_| {});
        },
    )
    .await;

    let response = raw_request(port, "OPTIONS", "/any-method", PREFLIGHT).await;
    assert_eq!(status_of(&response), 204, "{response}");
    assert_eq!(header_of(&response, "access-control-allow-credentials").as_deref(), Some("true"));
    assert_eq!(header_of(&response, "access-control-allow-headers").as_deref(), Some("authorization,content-type"));
    assert!(response.lines().any(|line| line.eq_ignore_ascii_case("vary: access-control-request-headers")), "{response}");
    let methods = header_of(&response, "access-control-allow-methods").unwrap();
    assert!(methods.split(", ").any(|method| method == "PATCH"), "{methods}");

    // Without requested headers there is nothing to list.
    let response = raw_request(port, "OPTIONS", "/any-method", "Origin: https://example.test\r\nAccess-Control-Request-Method: GET\r\n").await;
    assert_eq!(header_of(&response, "access-control-allow-headers").as_deref(), Some("*"), "{response}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cors_explicit_headers_ignore_the_requested_headers() {
    let port = 18732;
    start(
        port,
        |builder| {
            builder.configuration.insert(|cors: &mut CorsConfiguration| cors.allowed_headers = ["Content-Type".into()].into());
        },
        |app| {
            app.use_cors().map("/any-method", async |_| {});
        },
    )
    .await;

    let response = raw_request(port, "OPTIONS", "/any-method", PREFLIGHT).await;
    assert_eq!(status_of(&response), 204, "{response}");
    assert_eq!(header_of(&response, "access-control-allow-headers").as_deref(), Some("Content-Type"));
}
