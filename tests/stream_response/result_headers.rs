use asp_dot_rust::{
    AspError, HttpErrorResponse, api_controller,
    controller::{
        ActionResult, FromRoute, get,
        results::{Json, Raw, Xml, not_found, ok},
    },
    http_context::{HttpContext, HttpHeaderExt},
    logging::{LOGGER, LogLevel},
    macros::{controller_inject, controller_route},
};
use async_compression::{Level, tokio::write::BrotliEncoder};
use std::collections::BTreeMap;
use tokio::io::AsyncWriteExt;

use super::{Conn, Item, start_server, wait_for_log};

fn numbers() -> String {
    (0..2000).map(|number| format!("{number} ")).collect()
}

api_controller!(HeaderController {});

#[controller_route("/headers")]
#[controller_inject]
impl HeaderController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{kind}")]
    fn send(&mut self, kind: FromRoute<String>) -> Box<dyn ActionResult> {
        let headers = &mut self.http_context.response.headers;
        match kind.as_str() {
            // JSON object keys must be strings.
            "unserializable" => ok(Json(BTreeMap::from([((1u8, 2u8), 3u8)]))).into(),
            "problem" => {
                headers.set_content_type("application/problem+json");
                ok(Json(Item { name: "a" })).into()
            }
            "problem-model" => {
                let mut result = ok(Item { name: "a" });
                result.headers_mut().set_content_type("application/problem+json; charset=utf-8");
                result.into()
            }
            "atom" => {
                headers.set_content_type("application/atom+xml");
                ok(Item { name: "a" }).into()
            }
            "svg" => {
                headers.set_content_type("image/svg+xml");
                ok(Xml(Item { name: "a" })).into()
            }
            "pdf" => {
                headers.set_content_type("application/pdf");
                ok(Raw(numbers().into_bytes())).into()
            }
            "text" => ok(numbers()).into(),
            "png" => {
                headers.set_content_type("image/png");
                ok(Raw(b"png")).into()
            }
            "csv-model" => {
                headers.set_content_type("text/csv");
                ok(Item { name: "a" }).into()
            }
            "cookie" => {
                let mut result = ok("a");
                let headers = result.headers_mut();
                headers.append_str("Set-Cookie", "a=1");
                headers.append_str("Set-Cookie", "b=2");
                headers.insert_str("Vary", "Cookie");
                headers.insert_str("X-Set-By", "result");
                result.into()
            }
            _ => not_found("unknown kind").into(),
        }
    }
}

#[tokio::test]
async fn a_result_that_cannot_be_serialized_is_logged_as_an_error() {
    let mut logs = LOGGER::spawn_log_receiver();
    let mut conn = Conn::connect(start_server(|_| {}).await).await;
    let (head, body) = conn.get("/headers/unserializable", &[]).await;
    assert_eq!(head.status, 500);
    assert_eq!(body, b"Internal Server Error");
    let log = wait_for_log(&mut logs, "Action result not written").await;
    assert_eq!(log.level, LogLevel::Error);
}

#[tokio::test]
async fn results_keep_the_content_type_of_the_action() {
    let mut conn = Conn::connect(start_server(|_| {}).await).await;
    let (json, xml) = (br#"{"name":"a"}"#.as_slice(), b"<response><value><name>a</name></value></response>".as_slice());
    for (kind, accept, content_type, body, vary) in [
        ("problem", "*/*", "application/problem+json", json, None),
        ("problem-model", "application/xml", "application/problem+json; charset=utf-8", json, None),
        ("atom", "application/json", "application/atom+xml", xml, None),
        ("svg", "*/*", "image/svg+xml", xml, None),
        ("png", "*/*", "image/png", b"png", None),
        // A model is never CSV, so it is negotiated as usual.
        ("csv-model", "application/xml", "application/xml", xml, Some("Accept")),
    ] {
        let (head, received) = conn.get(&format!("/headers/{kind}"), &[("Accept", accept)]).await;
        assert_eq!(head.status, 200, "{kind}");
        assert_eq!(head.header("content-type"), Some(content_type), "{kind}");
        assert_eq!(head.header("vary"), vary, "{kind}");
        assert_eq!(received, body, "{kind}");
    }
}

#[tokio::test]
async fn results_and_errors_add_to_the_cookies_and_vary_of_middleware() {
    let port = start_server(|app| {
        app.Use(async |ctx, next| {
            ctx.response.headers.append_str("Set-Cookie", "session=1");
            ctx.response.headers.insert_str("Vary", "Accept-Language");
            ctx.response.headers.insert_str("X-Set-By", "middleware");
            if ctx.request.raw_path() == "/headers/error" {
                let mut response = HttpErrorResponse::new(http::StatusCode::CONFLICT, "taken");
                response.headers.append_str("Set-Cookie", "a=1");
                response.headers.append_str("Set-Cookie", "b=2");
                response.headers.insert_str("Vary", "Cookie");
                response.headers.insert_str("X-Set-By", "error");
                return Err(AspError::new("taken").with_error_response(response));
            }
            next(ctx).await
        });
    })
    .await;
    let mut conn = Conn::connect(port).await;
    for (kind, status, set_by) in [("cookie", 200, "result"), ("error", 409, "error")] {
        let (head, _) = conn.get(&format!("/headers/{kind}"), &[]).await;
        let values = |name: &str| head.headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone()).collect::<Vec<_>>();
        assert_eq!(head.status, status);
        assert_eq!(values("set-cookie"), ["session=1", "a=1", "b=2"], "{kind}");
        assert_eq!(values("vary"), ["Accept-Language", "Cookie"], "{kind}");
        assert_eq!(values("x-set-by"), [set_by], "{kind}");
    }
}

#[tokio::test]
async fn compression_uses_a_moderate_brotli_level_and_skips_compressed_formats() {
    let mut conn = Conn::connect(start_server(|app| _ = app.use_compression()).await).await;
    let mut encoder = BrotliEncoder::with_quality(Vec::new(), Level::Precise(5));
    encoder.write_all(numbers().as_bytes()).await.unwrap();
    encoder.shutdown().await.unwrap();
    let (head, body) = conn.get("/headers/text", &[("Accept-Encoding", "br")]).await;
    assert_eq!(head.header("content-encoding"), Some("br"));
    assert!(body == encoder.into_inner(), "{} bytes", body.len());

    let (head, body) = conn.get("/headers/pdf", &[("Accept-Encoding", "br")]).await;
    assert_eq!(head.header("content-encoding"), None);
    assert!(body == numbers().into_bytes(), "{} bytes", body.len());
}
