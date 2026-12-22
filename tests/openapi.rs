use asp_dot_rust::{
    ApplicationBuilder, api_controller,
    controller::openapi::ProducesResponse,
    http_context::CancellationToken,
    logging::LOGGER,
    prelude::*,
    third_party::{async_trait, http::StatusCode},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{str::FromStr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::OnceCell,
};

#[derive(Serialize, JsonSchema)]
struct Item {
    id: u32,
}

#[derive(Serialize, JsonSchema)]
struct Problem {
    error: String,
}

#[derive(Deserialize, JsonSchema)]
struct NewItem {
    name: String,
    tags: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Filter {
    term: String,
}

/// A query value without a `JsonSchema` impl.
struct Opaque;

impl FromStr for Opaque {
    type Err = std::convert::Infallible;

    fn from_str(_: &str) -> Result<Self, Self::Err> {
        Ok(Self)
    }
}

api_controller!(pub ItemsController {});

#[controller_route("items")]
#[produces(500, Problem)]
#[produces(401)]
#[controller_inject]
impl ItemsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{id}")]
    #[produces(200, Item)]
    #[produces(404, Problem)]
    fn get(&self) -> impl ActionResult {
        results::ok("")
    }

    #[get("/")]
    #[produces(200, Vec<Item>)]
    fn list(&self) -> impl ActionResult {
        results::ok("")
    }

    #[delete("/{id}")]
    #[produces(204)]
    #[produces(StatusCode::CONFLICT.as_u16(), Problem)]
    fn delete(&self) -> impl ActionResult {
        results::ok("")
    }

    #[get("/text")]
    #[produces(200, String)]
    #[produces(500, String)]
    fn text(&self) -> impl ActionResult {
        results::ok("")
    }

    #[get("/count")]
    fn count(&self) -> impl ActionResult {
        results::ok("")
    }
}

api_controller!(pub ParamsController {});

#[controller_route("params")]
#[controller_inject]
impl ParamsController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{id}/{slug}")]
    fn route_and_query(
        &self,
        id: FromRoute<u32>,
        #[bind(name = "q")] term: FromQuery<String>,
        page: FromOptionQuery<u32>,
        size: FromQuery<Option<u32>>,
        #[bind(default = 10)] limit: FromQuery<u32>,
        opaque: FromQuery<Opaque>,
        _cancellation: CancellationToken,
    ) -> impl ActionResult {
        let _ = (id, term, page, size, limit, opaque);
        results::ok("")
    }

    #[post("/body")]
    fn body(&self, item: Body<NewItem>) -> impl ActionResult {
        let item = item.into_inner();
        results::ok(format!("{} {}", item.name, item.tags.len()))
    }

    #[post("/text")]
    fn text(&self, text: Body<String>) -> impl ActionResult {
        let _ = text;
        results::ok("")
    }

    #[post("/form")]
    fn form(&self, form: Form<Filter>) -> impl ActionResult {
        results::ok(form.into_inner().term)
    }

    #[post("/fields")]
    fn fields(&self, name: FromBody<String>, age: FromOptionBody<u32>) -> impl ActionResult {
        let _ = (name, age);
        results::ok("")
    }

    #[post("/form-fields")]
    fn form_fields(&self, user: FromForm<String>, #[bind(default = false)] remember: FromForm<bool>) -> impl ActionResult {
        let _ = (user, remember);
        results::ok("")
    }
}

/// The document served by one application, shared by the tests of this binary.
async fn document() -> &'static Value {
    static DOCUMENT: OnceCell<Value> = OnceCell::const_new();
    DOCUMENT.get_or_init(fetch_document).await
}

async fn fetch_document() -> Value {
    LOGGER::disable();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut builder = ApplicationBuilder::new("openapi");
    builder.with_loopback_ip().with_http_port(port);
    builder.add_controllers();
    builder.add_swagger_gen();
    let mut app = builder.build();
    app.use_swagger();
    tokio::spawn(app.run());
    for _ in 0..100 {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)).await {
            stream.write_all(b"GET /swagger/v1/swagger.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).await.unwrap();
            let (_, body) = response.split_once("\r\n\r\n").expect("an HTTP response");
            return serde_json::from_str(body).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("server on port {port} did not start");
}

fn operation<'a>(document: &'a Value, path: &str, method: &str) -> &'a Value {
    let operation = &document["paths"][path][method];
    assert!(operation.is_object(), "no {method} {path} in {document}");
    operation
}

fn json_schema(response: &Value) -> &Value {
    &response["content"]["application/json"]["schema"]
}

fn parameter<'a>(operation: &'a Value, name: &str) -> &'a Value {
    let parameters = operation["parameters"].as_array().expect("parameters");
    parameters.iter().find(|parameter| parameter["name"] == name).unwrap_or_else(|| panic!("no parameter {name} in {operation}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn produces_documents_statuses_and_body_schemas() {
    let document = document().await;

    let get = &operation(document, "/items/{id}", "get")["responses"];
    assert_eq!(get["200"]["description"], "OK");
    assert_eq!(json_schema(&get["200"]), &json!({ "$ref": "#/components/schemas/Item" }));
    assert_eq!(json_schema(&get["404"]), &json!({ "$ref": "#/components/schemas/Problem" }));
    // Inherited from the controller.
    assert_eq!(json_schema(&get["500"]), &json!({ "$ref": "#/components/schemas/Problem" }));
    assert_eq!(get["401"], json!({ "description": "Unauthorized" }));

    let list = &operation(document, "/items", "get")["responses"];
    assert_eq!(json_schema(&list["200"]), &json!({ "type": "array", "items": { "$ref": "#/components/schemas/Item" } }));

    let delete = &operation(document, "/items/{id}", "delete")["responses"];
    assert_eq!(delete["204"], json!({ "description": "No Content" }));
    assert_eq!(json_schema(&delete["409"]), &json!({ "$ref": "#/components/schemas/Problem" }));
    assert!(delete.get("200").is_none(), "a declared 204 replaces the default 200: {delete}");

    // Text is text/plain, and the action replaces the controller's 500.
    let text = &operation(document, "/items/text", "get")["responses"];
    assert_eq!(text["200"]["content"], json!({ "text/plain": { "schema": { "type": "string" } } }));
    assert_eq!(text["500"]["content"], json!({ "text/plain": { "schema": { "type": "string" } } }));

    // Without a success status the action still documents 200 OK.
    let count = &operation(document, "/items/count", "get")["responses"];
    assert_eq!(count["200"], json!({ "description": "OK" }));
    assert!(count.get("500").is_some(), "{count}");

    let schemas = &document["components"]["schemas"];
    assert_eq!(schemas["Item"]["properties"]["id"]["type"], "integer");
    assert_eq!(schemas["Problem"]["required"], json!(["error"]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn info_describes_the_application_instead_of_the_framework() {
    assert_eq!(document().await["info"], json!({ "title": "openapi", "version": "1.0.0" }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn route_and_query_parameters_are_typed() {
    let operation = operation(document().await, "/params/{id}/{slug}", "get");
    let names: Vec<_> = operation["parameters"].as_array().unwrap().iter().map(|parameter| parameter["name"].as_str().unwrap()).collect();
    // Path parameters in path order, then query parameters in signature order. CancellationToken is not a parameter.
    assert_eq!(names, ["id", "slug", "q", "page", "size", "limit", "opaque"]);

    let id = parameter(operation, "id");
    assert_eq!((&id["in"], &id["required"], &id["schema"]["type"]), (&json!("path"), &json!(true), &json!("integer")));
    // A path segment without a FromRoute binder stays a required string.
    assert_eq!(parameter(operation, "slug")["schema"], json!({ "type": "string" }));

    // #[bind(name)] renames the parameter.
    let q = parameter(operation, "q");
    assert_eq!((&q["in"], &q["required"], &q["schema"]), (&json!("query"), &json!(true), &json!({ "type": "string" })));
    // FromOptionQuery<T>, FromQuery<Option<T>> and #[bind(default)] are optional, with the schema of T.
    for name in ["page", "size", "limit"] {
        let optional = parameter(operation, name);
        assert_eq!(optional["required"], false, "{name}");
        assert_eq!(optional["schema"]["type"], "integer", "{name}");
    }
    // A type without JsonSchema accepts any value.
    assert_eq!(parameter(operation, "opaque")["schema"], json!({}));
    assert!(operation.get("requestBody").is_none(), "{operation}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_bodies_and_forms_are_documented() {
    let document = document().await;

    let body = &operation(document, "/params/body", "post")["requestBody"];
    assert_eq!(body["required"], true);
    for media in ["application/json", "application/xml"] {
        assert_eq!(body["content"][media]["schema"], json!({ "$ref": "#/components/schemas/NewItem" }), "{media}");
    }
    assert_eq!(document["components"]["schemas"]["NewItem"]["required"], json!(["name", "tags"]));

    // Body<String> reads the raw text.
    let text = &operation(document, "/params/text", "post")["requestBody"];
    assert_eq!(text["content"], json!({ "text/plain": { "schema": { "type": "string" } } }));

    let form = &operation(document, "/params/form", "post")["requestBody"];
    assert_eq!(form["content"], json!({ "application/x-www-form-urlencoded": { "schema": { "$ref": "#/components/schemas/Filter" } } }));

    // FromBody fields make one object, FromOptionBody fields are optional.
    let fields = &operation(document, "/params/fields", "post")["requestBody"];
    let object = json!({
        "type": "object",
        "properties": { "name": { "type": "string" }, "age": { "type": "integer", "format": "uint32", "minimum": 0 } },
        "required": ["name"],
    });
    assert_eq!(fields["required"], true);
    for media in ["application/json", "application/xml"] {
        assert_eq!(fields["content"][media]["schema"], object, "{media}");
    }

    let form_fields = &operation(document, "/params/form-fields", "post")["requestBody"];
    let schema = &form_fields["content"]["application/x-www-form-urlencoded"]["schema"];
    assert_eq!(schema["properties"]["remember"], json!({ "type": "boolean" }));
    assert_eq!(schema["required"], json!(["user"]));
    assert_eq!(form_fields["content"].as_object().unwrap().len(), 1);
}

#[test]
#[should_panic(expected = "#[produces] status 42 is not an HTTP status code between 100 and 599")]
fn a_status_outside_the_http_range_fails_at_startup() {
    ProducesResponse::empty(42);
}
