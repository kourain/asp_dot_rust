use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::{api_controller, prelude::*};

#[derive(serde::Serialize)]
struct Problem {
    error: &'static str,
}

struct ItemRepository;

impl ItemRepository {
    fn find(&self, id: u32) -> Option<String> {
        (id != 0).then(|| format!("item {id}"))
    }

    fn reserve(&self, id: u32) -> AspResult<u32> {
        if id == 7 {
            return Err(AspError::from_result(results::conflict(Problem { error: "reserved" })));
        }
        Ok(id)
    }
}

api_controller!(pub ErrorResultsController {});

#[controller_route]
#[controller_inject]
impl ErrorResultsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/error-results/{id}")]
    async fn find(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
        let item = ItemRepository.find(*id).ok_or_else(|| results::not_found(format!("item {} not found", *id)))?;
        let id = ItemRepository.reserve(*id)?;
        Ok(results::ok(format!("{item} reserved as {id}")))
    }

    #[get("/error-results-borrowed")]
    fn borrowed(&self) -> AspResult<Box<dyn ActionResult + '_>> {
        Err(results::bad_request(Problem { error: "borrowed" }))?;
        Ok(results::ok(self.http_context.request.raw_path()).into())
    }

    #[get("/error-results-source")]
    fn with_source(&self) -> AspResult {
        let error = std::io::Error::other("storage offline");
        Err(AspError::new(error).with_result(results::service_unavailable("try again later")))
    }
}

asp_dot_rust::middleware!(RequireToken, |ctx, next| -> AspResult {
    if ctx.request.path() == "/error-results-guarded" {
        Err(results::unauthorized("token required"))?;
    }
    next.next_async(ctx).await
});

asp_dot_rust::middleware!(InspectResultError, |ctx, next| -> AspResult {
    let result = next.next_async(ctx).await;
    if ctx.request.path() == "/error-results-guarded" {
        let error = result.as_ref().expect_err("expected the guard error");
        assert_eq!(error.action_result().map(|result| result.status_code()), Some(http::StatusCode::UNAUTHORIZED));
        assert_eq!(error.to_string(), "action result 401 Unauthorized");
    }
    result
});

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_errors_carry_their_action_result() {
    let port = 18773;
    start(port, |_| {}, |app| {
        app.use_middleware::<InspectResultError>();
        app.use_middleware::<RequireToken>();
    })
    .await;

    for (path, status, body) in [
        ("/error-results/1", 200, "item 1 reserved as 1"),
        ("/error-results/0", 404, "item 0 not found"),
        ("/error-results/7", 409, r#"{"error":"reserved"}"#),
        ("/error-results-borrowed", 400, r#"{"error":"borrowed"}"#),
        ("/error-results-source", 503, "try again later"),
        ("/error-results-guarded", 401, "token required"),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
        assert_eq!(body_of(&response), body, "{path}");
        assert_eq!(header_of(&response, "content-length"), Some(body.len().to_string()), "{path}");
    }

    let text = raw_request(port, "GET", "/error-results/0", "").await;
    assert_eq!(header_of(&text, "content-type").as_deref(), Some("text/plain; charset=utf-8"));
    let guarded = raw_request(port, "GET", "/error-results-guarded", "").await;
    assert_eq!(header_of(&guarded, "content-type").as_deref(), Some("text/plain; charset=utf-8"));

    let xml = raw_request(port, "GET", "/error-results/7", "Accept: application/xml\r\n").await;
    assert_eq!(status_of(&xml), 409, "{xml}");
    assert_eq!(header_of(&xml, "content-type").as_deref(), Some("application/xml"));
    assert!(body_of(&xml).contains("<error>reserved</error>"), "{xml}");
}
