use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::{api_controller, http_context::HttpHeaderExt, prelude::*};

#[derive(serde::Serialize)]
struct Problem {
    error: &'static str,
}

struct Reserved;

impl From<Reserved> for RouteResult<Problem> {
    fn from(_: Reserved) -> Self {
        results::conflict(Problem { error: "reserved" })
    }
}

struct ItemRepository;

impl ItemRepository {
    fn find(&self, id: u32) -> Option<String> {
        (id != 0).then(|| format!("item {id}"))
    }

    fn reserve(&self, id: u32) -> Result<u32, Reserved> {
        if id == 7 { Err(Reserved) } else { Ok(id) }
    }

    fn reserve_or_error(&self, id: u32) -> AspResult<u32> {
        self.reserve(id).map_err(|reserved| AspError::from_result(RouteResult::from(reserved)))
    }
}

api_controller!(pub TypedResultsController {});

#[controller_route]
#[controller_inject]
impl TypedResultsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/typed-results/{id}")]
    async fn find(&self, id: FromRoute<u32>) -> Result<impl ActionResult, impl ActionResult> {
        let Some(item) = ItemRepository.find(*id) else {
            return Err(results::not_found(format!("item {} not found", *id)));
        };
        Ok(results::ok(item))
    }

    #[get("/typed-results-reserve/{id}")]
    fn reserve(&self, id: FromRoute<u32>) -> Result<impl ActionResult, RouteResult<Problem>> {
        let id = ItemRepository.reserve(*id)?;
        Ok(results::created(format!("reserved {id}")))
    }

    #[get("/typed-results-borrowed")]
    fn borrowed(&self) -> Result<Box<dyn ActionResult + '_>, RouteResult<Problem>> {
        if self.http_context.request.query_values().is_empty() {
            return Err(results::bad_request(Problem { error: "borrowed" }));
        }
        Ok(results::ok(self.http_context.request.raw_path()).into())
    }

    #[get("/typed-results-empty/{id}")]
    async fn empty(&self, id: FromRoute<u32>) -> Result<(), RouteResult<&'static str>> {
        if *id == 0 {
            return Err(results::gone("deleted"));
        }
        Ok(())
    }
}

api_controller!(pub AspErrorResultsController {});

#[controller_route]
#[controller_inject]
impl AspErrorResultsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/asp-error-results/{id}")]
    async fn find(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
        let item = ItemRepository.find(*id).ok_or_else(|| results::not_found(format!("item {} not found", *id)))?;
        let id = ItemRepository.reserve_or_error(*id)?;
        Ok(results::ok(format!("{item} reserved as {id}")))
    }

    #[get("/asp-error-results-borrowed")]
    fn borrowed(&self) -> AspResult<Box<dyn ActionResult + '_>> {
        Err(results::bad_request(Problem { error: "borrowed" }))?;
        Ok(results::ok(self.http_context.request.raw_path()).into())
    }

    #[get("/asp-error-results-source")]
    fn with_source(&self) -> AspResult {
        let error = std::io::Error::other("storage offline");
        Err(AspError::new(error).with_result(results::service_unavailable("try again later")))
    }

    #[get("/asp-error-results-recovered")]
    fn recovered(&self) -> AspResult {
        Err(results::not_found("replaced by middleware").into())
    }
}

asp_dot_rust::middleware!(RequireToken, |ctx, next| -> AspResult {
    if ctx.request.path() == "/asp-error-results-guarded" {
        Err(results::unauthorized("token required"))?;
    }
    next.next_async(ctx).await
});

asp_dot_rust::middleware!(ObserveResultError, |ctx, next| -> AspResult {
    let result = next.next_async(ctx).await;
    let path = ctx.request.path().to_string();
    if path.starts_with("/typed-results") {
        assert!(result.is_ok(), "{path}: a typed error result is written by the router");
        return result;
    }
    let Err(error) = result else { return result };
    let status = error.action_result().map(|result| result.status_code().as_u16());
    ctx.response.headers.insert_str("x-observed-error", status.map_or("none".to_owned(), |status| status.to_string()));
    if path == "/asp-error-results-recovered" {
        ctx.response.status_code = http::StatusCode::ACCEPTED;
        ctx.response.body = b"recovered".to_vec();
        return Ok(());
    }
    if path == "/asp-error-results-guarded" {
        assert_eq!(error.to_string(), "action result 401 Unauthorized");
    }
    Err(error)
});

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn result_err_that_is_an_action_result_is_written_by_the_router() {
    let port = 18773;
    start(port, |_| {}, |app| {
        app.use_middleware::<ObserveResultError>();
    })
    .await;

    for (path, status, body) in [
        ("/typed-results/1", 200, "item 1"),
        ("/typed-results/0", 404, "item 0 not found"),
        ("/typed-results-reserve/1", 201, "reserved 1"),
        ("/typed-results-reserve/7", 409, r#"{"error":"reserved"}"#),
        ("/typed-results-borrowed", 400, r#"{"error":"borrowed"}"#),
        ("/typed-results-borrowed?id=1", 200, "/typed-results-borrowed"),
        ("/typed-results-empty/1", 204, ""),
        ("/typed-results-empty/0", 410, "deleted"),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
        assert_eq!(body_of(&response), body, "{path}");
        assert_eq!(header_of(&response, "x-observed-error"), None, "{path}");
    }

    let text = raw_request(port, "GET", "/typed-results/0", "").await;
    assert_eq!(header_of(&text, "content-type").as_deref(), Some("text/plain; charset=utf-8"));

    let xml = raw_request(port, "GET", "/typed-results-reserve/7", "Accept: application/xml\r\n").await;
    assert_eq!(status_of(&xml), 409, "{xml}");
    assert_eq!(header_of(&xml, "content-type").as_deref(), Some("application/xml"));
    assert!(body_of(&xml).contains("<error>reserved</error>"), "{xml}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asp_error_carries_its_action_result_through_middleware() {
    let port = 18774;
    start(port, |_| {}, |app| {
        app.use_middleware::<ObserveResultError>();
        app.use_middleware::<RequireToken>();
    })
    .await;

    for (path, status, body, observed) in [
        ("/asp-error-results/1", 200, "item 1 reserved as 1", None),
        ("/asp-error-results/0", 404, "item 0 not found", Some("404")),
        ("/asp-error-results/7", 409, r#"{"error":"reserved"}"#, Some("409")),
        ("/asp-error-results-borrowed", 400, r#"{"error":"borrowed"}"#, Some("400")),
        ("/asp-error-results-source", 503, "try again later", Some("503")),
        ("/asp-error-results-guarded", 401, "token required", Some("401")),
        ("/asp-error-results-recovered", 202, "recovered", Some("404")),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
        assert_eq!(body_of(&response), body, "{path}");
        assert_eq!(header_of(&response, "content-length"), Some(body.len().to_string()), "{path}");
        assert_eq!(header_of(&response, "x-observed-error").as_deref(), observed, "{path}");
    }

    let text = raw_request(port, "GET", "/asp-error-results/0", "").await;
    assert_eq!(header_of(&text, "content-type").as_deref(), Some("text/plain; charset=utf-8"));

    let xml = raw_request(port, "GET", "/asp-error-results/7", "Accept: application/xml\r\n").await;
    assert_eq!(status_of(&xml), 409, "{xml}");
    assert_eq!(header_of(&xml, "content-type").as_deref(), Some("application/xml"));
    assert!(body_of(&xml).contains("<error>reserved</error>"), "{xml}");
}
