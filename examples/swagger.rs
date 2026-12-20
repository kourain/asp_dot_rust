//! Swagger UI and an OpenAPI document generated from the controllers, with the `openapi` feature.
//!
//! Run `cargo run --example swagger --features openapi`, then open
//! <http://127.0.0.1:8080/swagger> or read <http://127.0.0.1:8080/swagger/v1/swagger.json>.
//!
//! Requests are documented from the action signature:
//! - `FromRoute<T>` is a path parameter, `FromQuery<T>` a query parameter. `FromOptionQuery<T>`,
//!   `FromQuery<Option<T>>` and `#[bind(default = ...)]` make it optional. `#[bind(name = "...")]` renames it.
//! - `Body<T>` is a JSON or XML request body, `Body<String>` a text body.
//! - `Form<T>` is an `application/x-www-form-urlencoded` body.
//! - `FromBody<T>` and `FromForm<T>` fields are the properties of one object body.
//!
//! Responses are declared with `#[produces]`:
//! - `#[produces(200, Todo)]`: status 200, body with the JSON schema of `Todo`.
//! - `#[produces(204)]`: status 204 without a body.
//! - `#[produces]` below `#[controller_route]` applies to every action of the controller. An action
//!   that declares the same status replaces it.
//! - An action that declares no success status (2xx or 3xx) also gets `200 OK`.
//!
//! Types derive `schemars::JsonSchema`. A parameter type without it is documented as any value.

use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};

use asp_dot_rust::{ApplicationBuilder, api_controller, prelude::*, third_party::async_trait};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, JsonSchema)]
struct Todo {
    id: u32,
    title: String,
    done: bool,
}

#[derive(Deserialize, JsonSchema)]
struct NewTodo {
    /// What to do.
    title: String,
}

#[derive(Deserialize, JsonSchema)]
struct Login {
    user: String,
    password: String,
}

/// The body of every error response.
#[derive(Serialize, JsonSchema)]
struct Problem {
    error: String,
}

fn problem(error: impl Into<String>) -> Problem {
    Problem { error: error.into() }
}

static TODOS: LazyLock<Mutex<BTreeMap<u32, Todo>>> = LazyLock::new(|| {
    Mutex::new(BTreeMap::from([
        (1, Todo { id: 1, title: "Buy milk".into(), done: false }),
        (2, Todo { id: 2, title: "Write docs".into(), done: true }),
    ]))
});

api_controller!(pub TodoController {});

#[controller_route("todos")]
#[produces(500, Problem)]
#[controller_inject]
impl TodoController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    // Query parameters: `q` is required, `done` is optional, `limit` defaults to 20.
    #[get("/")]
    #[produces(200, Vec<Todo>)]
    fn list(&self, #[bind(name = "q")] search: FromQuery<String>, done: FromOptionQuery<bool>, #[bind(default = 20)] limit: FromQuery<usize>) -> impl ActionResult {
        let todos = TODOS.lock().unwrap();
        let found = todos
            .values()
            .filter(|todo| todo.title.to_lowercase().contains(&search.to_lowercase()))
            .filter(|todo| done.is_none_or(|done| todo.done == done))
            .take(*limit)
            .cloned()
            .collect::<Vec<_>>();
        results::ok(found)
    }

    // A path parameter typed as an integer.
    #[get("/{id}")]
    #[produces(200, Todo)]
    #[produces(404, Problem)]
    fn get(&self, id: FromRoute<u32>) -> Box<dyn ActionResult> {
        match TODOS.lock().unwrap().get(&id) {
            Some(todo) => results::ok(todo.clone()).into(),
            None => results::not_found(problem(format!("todo {} not found", *id))).into(),
        }
    }

    // A JSON or XML request body.
    #[post("/")]
    #[produces(201, Todo)]
    #[produces(400, Problem)]
    fn create(&self, body: Body<NewTodo>) -> Box<dyn ActionResult> {
        let title = body.into_inner().title;
        if title.trim().is_empty() {
            return results::bad_request(problem("title is required")).into();
        }
        let mut todos = TODOS.lock().unwrap();
        let id = todos.keys().last().map_or(1, |last| last + 1);
        let todo = Todo { id, title, done: false };
        todos.insert(id, todo.clone());
        results::created(todo).into()
    }

    // Body fields: the document shows one object with `title` (optional) and `done` (required).
    #[patch("/{id}")]
    #[produces(200, Todo)]
    #[produces(404, Problem)]
    fn update(&self, id: FromRoute<u32>, title: FromOptionBody<String>, done: FromBody<bool>) -> Box<dyn ActionResult> {
        let mut todos = TODOS.lock().unwrap();
        let Some(todo) = todos.get_mut(&id) else {
            return results::not_found(problem(format!("todo {} not found", *id))).into();
        };
        if let Some(title) = title.into_inner() {
            todo.title = title;
        }
        todo.done = *done;
        results::ok(todo.clone()).into()
    }

    #[delete("/{id}")]
    #[produces(204)]
    #[produces(404, Problem)]
    fn delete(&self, id: FromRoute<u32>) -> Box<dyn ActionResult> {
        match TODOS.lock().unwrap().remove(&id) {
            Some(_) => results::no_content().into(),
            None => results::not_found(problem(format!("todo {} not found", *id))).into(),
        }
    }

    // Replaces the controller-wide 500 with a text body. No success status declared: 200 OK is added.
    #[get("/health")]
    #[produces(500, String)]
    fn health(&self) -> impl ActionResult {
        results::ok("ok")
    }
}

api_controller!(pub AccountController {});

#[controller_route("account")]
#[controller_inject]
impl AccountController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    // An application/x-www-form-urlencoded body.
    #[post("/login")]
    #[produces(204)]
    #[produces(401, Problem)]
    fn login(&self, form: Form<Login>) -> Box<dyn ActionResult> {
        let login = form.into_inner();
        if login.user == "admin" && login.password == "admin" {
            results::no_content().into()
        } else {
            results::unauthorized(problem("wrong user or password")).into()
        }
    }
}

#[tokio::main]
async fn main() {
    let mut builder = ApplicationBuilder::new("Todos");
    builder.add_controllers();
    builder.add_swagger_gen();
    let mut app = builder.build();
    app.use_swagger();
    app.run().await;
}
