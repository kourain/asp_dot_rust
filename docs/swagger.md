# Swagger / OpenAPI

With the `openapi` feature, ASP.RS builds an OpenAPI 3.2 document from controller actions registered by `add_controllers()` and serves Swagger UI. Parameters and request bodies come from the action signature, responses from `#[produces]`. Handlers registered with `app.map()` are omitted.

## Enable

The `openapi` feature brings the Swagger middleware, the document generator and `schemars` for schemas. It also enables `controller`. Without it, `add_swagger_gen()`, `use_swagger()` and the `services::openapi` module do not exist, and routes record no documentation. `#[produces]` still compiles and records nothing.

```toml
asp_dot_rust = { version = "0.3", features = ["openapi"] }
schemars = "1"
```

```rust
use asp_dot_rust::ApplicationBuilder;

let mut builder = ApplicationBuilder::new("MyApp");
builder.add_controllers();
builder.add_swagger_gen();
let mut app = builder.build();
app.use_swagger();
```

Call `builder.add_swagger_gen()` before `builder.build()` to register the `OpenApiService` required by Swagger. Then call `app.use_swagger()` to serve the UI and OpenAPI document. See [examples/swagger.rs](../examples/swagger.rs) for a runnable application.

## Endpoints

| Path | Response |
| ---- | -------- |
| `/swagger`, `/swagger/`, `/swagger/index.html` | Swagger UI HTML with assets from the CDN |
| `/swagger/v1/swagger.json`, `/swagger/v1/swagger.json/` | OpenAPI 3.2 JSON document |

Use GET to retrieve the UI or document. The middleware dispatches on the path alone, so other HTTP methods also reach these handlers.

## Document content

`info.title` is the name passed to `ApplicationBuilder::new`, and `info.version` is `1.0.0`.

For each registered route the generator emits:

- path (matchit style, e.g. `/home/{id}`)
- HTTP method
- `tags`: controller name
- `operationId` uses `{Controller}_{action}` and adds the method and path when needed for uniqueness
- path and query parameters and the request body, see [Parameters and request bodies](#parameters-and-request-bodies)
- responses declared with `#[produces]`, see [Response types](#response-types). Without a success status (2xx or 3xx) the action also gets `200` with description `OK`.
- `components.schemas` with the named types that parameters, bodies and responses reference with `$ref`

## Parameters and request bodies

The binders of an action describe its request.

| Binder | Document |
| ------ | -------- |
| `FromRoute<T>` | Path parameter with the schema of `T`. A `{name}` segment without a binder is a string. |
| `FromQuery<T>` | Required query parameter with the schema of `T` |
| `FromOptionQuery<T>`, `FromQuery<Option<T>>` | Optional query parameter with the schema of `T` |
| `Body<T>` | Request body as `application/json` and `application/xml`. `Body<String>` is `text/plain`. |
| `Form<T>` | Request body as `application/x-www-form-urlencoded` |
| `FromBody<T>`, `FromOptionBody<T>` | One property of an object body as JSON and XML. Each property without `Option` is required. |
| `FromForm<T>`, `FromOptionForm<T>` | One property of an object body as `application/x-www-form-urlencoded` |
| `CancellationToken` | Not documented |

`#[bind(name = "q")]` sets the documented name. `#[bind(default = ...)]` makes the parameter or property optional. Path parameters are always required. Query parameters follow the path parameters, in the order of the signature.

```rust
#[get("/{id}")]
fn find(
    &self,
    id: FromRoute<u32>,                         // path, integer
    #[bind(name = "q")] term: FromQuery<String>, // query `q`, required
    page: FromOptionQuery<u32>,                  // query, optional
    #[bind(default = 20)] limit: FromQuery<u32>, // query, optional
) -> impl ActionResult { /* ... */ }

#[patch("/{id}")]
fn update(&self, id: FromRoute<u32>, title: FromOptionBody<String>, done: FromBody<bool>) -> impl ActionResult {
    // body: { "title": string, "done": boolean }, required: ["done"]
}
```

## Response types

Declare the responses of an action with `#[produces(status, Type)]`, or `#[produces(status)]` for a response without a body. Repeat the attribute once per status. The status is a `u16` expression such as `404` or `StatusCode::CONFLICT.as_u16()`. A literal outside 100 to 599, or the same literal twice on one item, is a compile error. Another expression is checked when the controllers are registered.

A body whose schema is a plain string, such as `String`, is documented as `text/plain`, other bodies as `application/json`.

```rust
use asp_dot_rust::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

#[derive(Serialize, JsonSchema)]
struct Todo {
    id: u32,
    title: String,
}

#[derive(Serialize, JsonSchema)]
struct Problem {
    error: String,
}

#[controller_route("todos")]
#[produces(500, Problem)] // every action of the controller
#[controller_inject]
impl TodoController {
    #[get("/{id}")]
    #[produces(200, Todo)]
    #[produces(404, Problem)]
    fn get(&self, id: FromRoute<u32>) -> Box<dyn ActionResult> { /* ... */ }

    #[delete("/{id}")]
    #[produces(204)]
    #[produces(404, Problem)]
    fn delete(&self, id: FromRoute<u32>) -> Box<dyn ActionResult> { /* ... */ }
}
```

`#[produces]` below `#[controller_route]` applies to every action of the controller. An action that declares the same status replaces it. `#[produces]` describes the document only: it does not check what the action returns.

## Schemas

Schemas come from `schemars::JsonSchema`, usually `#[derive(JsonSchema)]`. Named types go to `components.schemas` and are referenced with `$ref`. Doc comments become descriptions.

- The type of `#[produces(status, Type)]` must implement `JsonSchema`. A missing impl is a compile error.
- A parameter or body type without `JsonSchema` still compiles. It is documented with the empty schema `{}`, which accepts any value.

Schemas describe how types are deserialized, the `schemars` default. A field with `#[serde(default)]` is therefore optional in both request and response schemas.

## Dependencies

- `serde_json` for JSON serialization
- `schemars` for schemas
- Swagger UI assets are loaded from `unpkg.com` (no local static files required)
