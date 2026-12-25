use asp_dot_rust::{
    api_controller,
    controller::{
        ActionResult, FromRoute, get,
        results::{Json, Raw, Xml, not_found, ok},
    },
    http_context::{HttpContext, HttpHeaderExt},
    logging::{LOGGER, LogLevel},
    macros::{controller_inject, controller_route},
};
use std::collections::BTreeMap;

use super::{Conn, Item, start_server, wait_for_log};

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
            "png" => {
                headers.set_content_type("image/png");
                ok(Raw(b"png")).into()
            }
            "csv-model" => {
                headers.set_content_type("text/csv");
                ok(Item { name: "a" }).into()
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
