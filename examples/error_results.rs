//! Two ways for an action to answer with an error response.
//!
//! 1. `Result<Ok, Err>`: both sides are responses. The router sends the error at once.
//!    Middleware does not see an error. Use it for expected outcomes such as 404 or 409.
//! 2. `AspResult`: the error goes up through middleware, which can log or replace it.
//!    If nothing handles it, the server sends the response attached to the error.
//!
//! Run `cargo run --example error_results`, then:
//!
//! ```sh
//! curl -i http://127.0.0.1:8080/todos/1             # 200 Buy milk
//! curl -i http://127.0.0.1:8080/todos/9             # 404 todo 9 not found
//! curl -i -X POST http://127.0.0.1:8080/todos/1/done   # 200 done
//! curl -i -X POST http://127.0.0.1:8080/todos/2/done   # 409 {"error":"already done"}
//! curl -i -X POST http://127.0.0.1:8080/todos/9/done   # 404 {"error":"not found"}
//! curl -i -X DELETE http://127.0.0.1:8080/todos/9      # 404, and LogErrors prints the error
//! ```

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use asp_dot_rust::{ApplicationBuilder, api_controller, prelude::*, third_party::async_trait};

struct Todo {
    title: &'static str,
    done: bool,
}

static TODOS: LazyLock<Mutex<HashMap<u32, Todo>>> = LazyLock::new(|| {
    Mutex::new(HashMap::from([
        (1, Todo { title: "Buy milk", done: false }),
        (2, Todo { title: "Write docs", done: true }),
    ]))
});

#[derive(serde::Serialize)]
struct Problem {
    error: &'static str,
}

/// A domain error. Its `From` impl picks the response, so `?` works in an action.
enum TodoError {
    NotFound,
    AlreadyDone,
}

impl From<TodoError> for RouteResult<Problem> {
    fn from(error: TodoError) -> Self {
        match error {
            TodoError::NotFound => results::not_found(Problem { error: "not found" }),
            TodoError::AlreadyDone => results::conflict(Problem { error: "already done" }),
        }
    }
}

fn complete(id: u32) -> Result<(), TodoError> {
    let mut todos = TODOS.lock().unwrap();
    let todo = todos.get_mut(&id).ok_or(TodoError::NotFound)?;
    if todo.done {
        return Err(TodoError::AlreadyDone);
    }
    todo.done = true;
    Ok(())
}

api_controller!(pub TodoController {});

#[controller_route("todos")]
#[controller_inject]
impl TodoController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    // Way 1: each side is a response.
    #[get("/{id}")]
    fn get(&self, id: FromRoute<u32>) -> Result<impl ActionResult, impl ActionResult> {
        match TODOS.lock().unwrap().get(&id) {
            Some(todo) => Ok(results::ok(todo.title)),
            None => Err(results::not_found(format!("todo {} not found", *id))),
        }
    }

    // Way 1 with `?`: TodoError becomes RouteResult<Problem> through From.
    // One RouteResult<Problem> type covers both 404 and 409.
    #[post("/{id}/done")]
    fn done(&self, id: FromRoute<u32>) -> Result<impl ActionResult, RouteResult<Problem>> {
        complete(*id)?;
        Ok(results::ok("done"))
    }

    // Way 2: `?` turns the RouteResult into an AspError that carries it.
    // The error passes through LogErrors before the server sends the 404.
    #[delete("/{id}")]
    fn delete(&self, id: FromRoute<u32>) -> AspResult<impl ActionResult> {
        let removed = TODOS.lock().unwrap().remove(&id);
        removed.ok_or_else(|| results::not_found(format!("todo {} not found", *id)))?;
        Ok(results::no_content())
    }
}

// Sees errors from way 2 only. Way 1 reaches it as Ok.
asp_dot_rust::middleware!(pub LogErrors, |ctx, next| -> AspResult {
    let result = next.next_async(ctx).await;
    if let Err(error) = &result {
        let status = error.action_result().map(|response| response.status_code());
        println!("{} {} failed: {error}, response {status:?}", ctx.request.method, ctx.request.path());
    }
    result
});

#[tokio::main]
async fn main() {
    let mut builder = ApplicationBuilder::new("Todos");
    builder.add_controllers();
    let mut app = builder.build();
    app.use_middleware::<LogErrors>();
    app.run().await;
}
