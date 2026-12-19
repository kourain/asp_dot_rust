use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::{api_controller, prelude::*};

struct ItemRepository;

impl ItemRepository {
    fn find(&self, id: u32) -> AspResult<String> {
        if id == 0 {
            Err(std::io::Error::other("storage offline"))?;
        }
        Ok(format!("item {id}"))
    }
}

api_controller!(pub ErrorResultsController {});

#[controller_route]
#[controller_inject]
impl ErrorResultsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/asp-results/{id}")]
    async fn find(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
        results::ok(ItemRepository.find(*id)?)
    }

    #[get("/asp-results-branch/{id}")]
    fn branch(&self, id: FromRoute<u32>) -> AspResult<Box<dyn ActionResult + '_>> {
        if *id == 0 {
            return results::bad_request("id must be positive").boxed();
        }
        results::ok(self.http_context.request.raw_path()).boxed()
    }

    #[get("/asp-results-header")]
    fn header(&self) -> AspResult<impl ActionResult> {
        let mut result = results::created("made")?;
        result.headers_mut().append("set-cookie", "a=1".parse().unwrap());
        result.headers_mut().append("set-cookie", "b=2".parse().unwrap());
        Ok(result)
    }

    #[get("/asp-results-redirect")]
    fn redirect(&self, to: FromQuery<String>) -> AspResult<impl ActionResult> {
        results::redirect(to.into_inner())
    }

    #[get("/asp-results-empty")]
    fn empty(&self) -> AspResult<impl ActionResult> {
        results::no_content()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_helpers_return_asp_result() {
    let port = 18773;
    start(port, |_| {}, |_| {}).await;

    for (path, status, body) in [
        ("/asp-results/1", 200, "item 1"),
        ("/asp-results/0", 500, "Internal Server Error"),
        ("/asp-results-branch/0", 400, "id must be positive"),
        ("/asp-results-branch/1", 200, "/asp-results-branch/1"),
        ("/asp-results-header", 201, "made"),
        ("/asp-results-redirect?to=/items", 302, ""),
        ("/asp-results-redirect?to=%0A", 500, "Internal Server Error"),
        ("/asp-results-empty", 204, ""),
    ] {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
        assert_eq!(body_of(&response), body, "{path}");
    }

    let header = raw_request(port, "GET", "/asp-results-header", "").await;
    assert_eq!(header.matches("set-cookie:").count(), 2, "{header}");
    let redirect = raw_request(port, "GET", "/asp-results-redirect?to=/items", "").await;
    assert_eq!(header_of(&redirect, "location").as_deref(), Some("/items"));
}
