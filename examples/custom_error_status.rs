//! Turning your own error type into a status code and custom headers, with what the `dev`
//! branch supports.
//!
//! A. `AspResult` + `impl From<TodoError> for AspError`: `?` works. The error carries its
//!    response, so the listener sends it without logging an error. The body and headers are
//!    sent as is, without content negotiation, so set `Content-Type` yourself.
//! B. `Box<dyn ActionResult>` + `impl From<TodoError> for Box<dyn ActionResult>`: content
//!    negotiation and no error log, but no `?`, so you `match` the result.
//!
//! Run `cargo run --example custom_error_status`, then:
//!
//! ```sh
//! curl -i -X POST http://127.0.0.1:8080/todos/a/1   # 200 done
//! curl -i -X POST http://127.0.0.1:8080/todos/a/0   # 404 {"error":"not found"}, x-error-code: TODO_NOT_FOUND
//! curl -i -X POST http://127.0.0.1:8080/todos/a/2   # 409 {"error":"already done"}, x-error-code: TODO_ALREADY_DONE
//! curl -i -X POST http://127.0.0.1:8080/todos/b/1   # 200 done
//! curl -i -X POST http://127.0.0.1:8080/todos/b/0   # 404 not found, x-error-code: TODO_NOT_FOUND
//! curl -i -X POST http://127.0.0.1:8080/todos/b/2   # 409 already done, x-error-code: TODO_ALREADY_DONE
//! ```

use asp_dot_rust::{
    ApplicationBuilder, HttpErrorResponse, api_controller, prelude::*,
    third_party::{
        async_trait,
        http::{HeaderValue, StatusCode, header},
    },
};

enum TodoError {
    NotFound,
    AlreadyDone,
}

impl TodoError {
    fn status(&self) -> StatusCode {
        match self {
            TodoError::NotFound => StatusCode::NOT_FOUND,
            TodoError::AlreadyDone => StatusCode::CONFLICT,
        }
    }

    fn message(&self) -> &'static str {
        match self {
            TodoError::NotFound => "not found",
            TodoError::AlreadyDone => "already done",
        }
    }

    fn code(&self) -> HeaderValue {
        HeaderValue::from_static(match self {
            TodoError::NotFound => "TODO_NOT_FOUND",
            TodoError::AlreadyDone => "TODO_ALREADY_DONE",
        })
    }
}

fn complete(id: u32) -> Result<(), TodoError> {
    match id {
        0 => Err(TodoError::NotFound),
        2 => Err(TodoError::AlreadyDone),
        _ => Ok(()),
    }
}

// A: the error carries a status, headers and body for the listener to send.
impl From<TodoError> for AspError {
    fn from(error: TodoError) -> Self {
        let body = format!(r#"{{"error":"{}"}}"#, error.message());
        let mut response = HttpErrorResponse::new(error.status(), body);
        response.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
        response.headers.insert("x-error-code", error.code());
        AspError::new(error.message()).with_error_response(response)
    }
}

// B: the error becomes an ordinary action result.
impl From<TodoError> for Box<dyn ActionResult> {
    fn from(error: TodoError) -> Self {
        let mut result = RouteResult::new(error.status(), error.message());
        result.headers_mut().insert("x-error-code", error.code());
        result.into()
    }
}

api_controller!(pub TodoController {});

#[controller_route("todos")]
#[controller_inject]
impl TodoController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[post("/a/{id}")]
    fn done_a(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
        complete(*id)?;
        Ok(results::ok("done"))
    }

    #[post("/b/{id}")]
    fn done_b(&self, id: FromRoute<u32>) -> Box<dyn ActionResult> {
        match complete(*id) {
            Ok(()) => results::ok("done").into(),
            Err(error) => error.into(),
        }
    }
}

#[tokio::main]
async fn main() {
    let mut builder = ApplicationBuilder::new("Todos");
    builder.add_controllers();
    builder.build().run().await;
}
