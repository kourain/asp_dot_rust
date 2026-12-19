#[cfg(not(debug_assertions))]
use asp_dot_rust::controller::route;
use asp_dot_rust::{
    AspResult,
    api_controller,
    controller::{ActionResult, get, post, put, results},
    http_context::{HttpContext, HttpHeaderExt},
    logging::LOGGER,
    macros::{controller_inject, controller_route},
};

api_controller!(pub HomeController {
    temp: String,
});

#[controller_route]
#[controller_inject]
impl HomeController {
    fn new(http_context: HttpContext) -> Self {
        Self {
            temp: Default::default(),
            http_context,
        }
    }
    #[get("/")]
    pub async fn index(&mut self) -> AspResult<impl ActionResult> {
        LOGGER::info("Handling index action".to_string());
        self.http_context.response.headers.insert_str("Content-Type", "text/html");
        self.http_context.response.status_code = http::StatusCode::OK;
        results::ok("<html><body><h1>Hello, World!</h1></body></html>")
    }

    #[post("/update")]
    pub fn update(&mut self) -> AspResult<impl ActionResult> {
        results::ok(self.temp.clone())
    }

    #[put("/replace")]
    pub async fn replace(&mut self) -> AspResult<impl ActionResult> {
        results::ok(self.temp.clone())
    }

    #[cfg(not(debug_assertions))]
    #[route(["get", "post"], "/health")]
    pub async fn health(&self) -> AspResult<impl ActionResult> {
        results::ok("ok".to_string())
    }
}
