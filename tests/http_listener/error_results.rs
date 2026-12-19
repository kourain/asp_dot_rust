use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::{api_controller, prelude::*};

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
}

api_controller!(pub ErrorResultsController {});

#[controller_route]
#[controller_inject]
impl ErrorResultsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/error-results/{id}")]
    async fn find(&self, id: FromRoute<u32>) -> Result<impl ActionResult, impl ActionResult> {
        let Some(item) = ItemRepository.find(*id) else {
            return Err(results::not_found(format!("item {} not found", *id)));
        };
        Ok(results::ok(item))
    }

    #[get("/error-results-reserve/{id}")]
    fn reserve(&self, id: FromRoute<u32>) -> Result<impl ActionResult, RouteResult<Problem>> {
        let id = ItemRepository.reserve(*id)?;
        Ok(results::created(format!("reserved {id}")))
    }

    #[get("/error-results-borrowed")]
    fn borrowed(&self) -> Result<Box<dyn ActionResult + '_>, RouteResult<Problem>> {
        if self.http_context.request.query_values().is_empty() {
            return Err(results::bad_request(Problem { error: "borrowed" }));
        }
        Ok(results::ok(self.http_context.request.raw_path()).into())
    }

    #[get("/error-results-empty/{id}")]
    async fn empty(&self, id: FromRoute<u32>) -> Result<(), RouteResult<&'static str>> {
        if *id == 0 {
            return Err(results::gone("deleted"));
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn result_err_that_is_an_action_result_is_written() {
    let port = 18773;
    start(port, |_| {}, |_| {}).await;

    for (path, status, body) in [
        ("/error-results/1", 200, "item 1"),
        ("/error-results/0", 404, "item 0 not found"),
        ("/error-results-reserve/1", 201, "reserved 1"),
        ("/error-results-reserve/7", 409, r#"{"error":"reserved"}"#),
        ("/error-results-borrowed", 400, r#"{"error":"borrowed"}"#),
        ("/error-results-borrowed?id=1", 200, "/error-results-borrowed"),
        ("/error-results-empty/1", 204, ""),
        ("/error-results-empty/0", 410, "deleted"),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
        assert_eq!(body_of(&response), body, "{path}");
    }

    let text = raw_request(port, "GET", "/error-results/0", "").await;
    assert_eq!(header_of(&text, "content-type").as_deref(), Some("text/plain; charset=utf-8"));

    let xml = raw_request(port, "GET", "/error-results-reserve/7", "Accept: application/xml\r\n").await;
    assert_eq!(status_of(&xml), 409, "{xml}");
    assert_eq!(header_of(&xml, "content-type").as_deref(), Some("application/xml"));
    assert!(body_of(&xml).contains("<error>reserved</error>"), "{xml}");
}
