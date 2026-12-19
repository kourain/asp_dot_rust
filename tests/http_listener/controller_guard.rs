use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::{
    api_controller,
    controller::{ActionResult, get, results},
    http_context::HttpContext,
    macros::controller,
};
use futures_util::FutureExt;
use std::{panic::AssertUnwindSafe, time::Duration};

api_controller!(GuardController {});

#[controller]
impl GuardController {
    fn new(mut http_context: HttpContext) -> Self {
        assert!(!http_context.clone().try_acquire());
        http_context.set_item("phase", "constructor");
        #[cfg(panic = "unwind")]
        if http_context.request.raw_path() == "/guard/constructor" {
            panic!("constructor panic");
        }
        Self { http_context }
    }

    #[get("/guard/borrowed")]
    async fn borrowed(&self) -> Box<dyn ActionResult + '_> {
        std::future::pending::<()>().await;
        results::ok(self.http_context.request.raw_path()).into()
    }

    #[get("/guard/{case}")]
    async fn run(&mut self) -> impl ActionResult {
        self.http_context.set_item("phase", "action");
        match self.http_context.request.raw_path() {
            "/guard/cancel" => std::future::pending().await,
            #[cfg(panic = "unwind")]
            "/guard/panic" => panic!("action panic"),
            _ => results::ok("done"),
        }
    }
}

impl Drop for GuardController {
    fn drop(&mut self) {
        self.http_context.set_item("phase", "dropped");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn controller_returns_exclusive_access_even_on_cancellation_and_unwind() {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    start(
        port,
        |_| {},
        |app| {
            app.Use(async |ctx, next| {
                let mut other = ctx.clone();
                assert!(!other.try_acquire());
                let id = *ctx.request.request_id;
                let outcome = tokio::time::timeout(Duration::from_millis(500), AssertUnwindSafe(next(ctx)).catch_unwind()).await;
                assert!(!other.try_acquire());
                assert_eq!(*ctx.request.request_id, id);
                let phase = ctx.take_item::<&'static str>("phase").unwrap();
                ctx.response.headers.insert("x-phase", phase.parse().unwrap());
                match outcome {
                    Ok(Ok(result)) => result.unwrap(),
                    Ok(Err(_)) => ctx.response.status_code = http::StatusCode::INTERNAL_SERVER_ERROR,
                    Err(_) => ctx.response.status_code = http::StatusCode::REQUEST_TIMEOUT,
                }
            });
        },
    )
    .await;

    for (case, status, phase) in [
        ("normal", 200, "dropped"),
        ("cancel", 408, "dropped"),
        ("borrowed", 408, "dropped"),
        #[cfg(panic = "unwind")]
        ("panic", 500, "dropped"),
        #[cfg(panic = "unwind")]
        ("constructor", 500, "constructor"),
    ] {
        let response = raw_request(port, "GET", &format!("/guard/{case}"), "").await;
        assert_eq!(status_of(&response), status, "{case}: {response}");
        assert_eq!(header_of(&response, "x-phase").as_deref(), Some(phase), "{case}");
        if case == "normal" {
            assert_eq!(body_of(&response), "done");
        }
    }
}
