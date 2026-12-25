use asp_dot_rust::{
    api_controller,
    controller::{
        ActionResult, FromRoute, get,
        results::{Json, not_found, ok},
    },
    http_context::HttpContext,
    logging::{LOGGER, LogLevel},
    macros::{controller_inject, controller_route},
};
use std::collections::BTreeMap;

use super::{Conn, start_server, wait_for_log};

api_controller!(HeaderController {});

#[controller_route("/headers")]
#[controller_inject]
impl HeaderController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{kind}")]
    fn send(&self, kind: FromRoute<String>) -> Box<dyn ActionResult> {
        match kind.as_str() {
            // JSON object keys must be strings.
            "unserializable" => ok(Json(BTreeMap::from([((1u8, 2u8), 3u8)]))).into(),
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
