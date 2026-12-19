//! Values that do not fit the parameters of an action. Without an `InvalidModelStateResponseFactory` the response is
//! the text of the first error. With one, the application creates the response from all of them.
mod ports;

use asp_dot_rust::{
    ApplicationBuilder, api_controller,
    controller::results::Json,
    http_context::CancellationToken,
    logging::LOGGER,
    macros::{DependencyInjectableService, inject},
    prelude::*,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use ControllerActionFieldValidate as Rule;

#[derive(Deserialize)]
struct User {
    name: String,
    age: u32,
    #[serde(default)]
    address: Option<Address>,
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    role: Role,
}

#[derive(Deserialize)]
struct Address {
    city: String,
    zip: u32,
}

#[derive(Deserialize)]
struct Item {
    price: f64,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "lowercase")]
enum Role {
    #[default]
    Member,
    Admin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    name: String,
    age: u32,
}

/// serde buffers the fields of the inner struct, which hides their names.
#[derive(Deserialize)]
struct Page {
    #[serde(flatten)]
    range: Range,
}

#[derive(Deserialize)]
struct Range {
    from: u32,
}

impl Validate for Address {
    fn validate(&self) -> Result<(), ValidationError> {
        Rule::length(&self.city, "address.city", (1, 80))?;
        Rule::min(&self.zip, "address.zip", 1)
    }
}

impl Validate for User {
    fn validate(&self) -> Result<(), ValidationError> {
        let mut model_state = ModelState::default();
        model_state.check(Rule::length(&self.name, "name", (1, 80)));
        if self.age > 150 {
            model_state.add_model_error("age", "is not plausible");
        }
        if let Some(address) = &self.address {
            model_state.check(address.validate());
        }
        if self.items.iter().any(|item| item.price < 0.0) && matches!(self.role, Role::Member) {
            model_state.add_model_error("", "a member cannot sell");
        }
        model_state.into_result()
    }
}

api_controller!(pub ModelController {});

#[controller_route("model")]
#[controller_inject]
impl ModelController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[post("/user")]
    fn user(&self, user: Body<User>) -> AspResult<impl ActionResult> {
        results::ok(user.name.clone())
    }

    #[post("/login")]
    fn login(&self, login: Form<Login>) -> AspResult<impl ActionResult> {
        results::ok(format!("{} {}", login.name, login.age))
    }

    #[post("/strict")]
    fn strict(&self, login: Body<Login>) -> AspResult<impl ActionResult> {
        results::ok(login.name.clone())
    }

    #[post("/page")]
    fn page(&self, page: Body<Page>) -> AspResult<impl ActionResult> {
        results::ok(page.range.from.to_string())
    }

    #[post("/members")]
    fn members(&self, name: FromBody<String>, #[validate(max(150))] age: FromBody<u32>, address: FromBody<Address>) -> AspResult<impl ActionResult> {
        results::ok(format!("{} {} {}", *name, *age, address.city))
    }

    #[post("/fields")]
    fn fields(&self, name: FromForm<String>, #[validate(max(150))] age: FromForm<u32>) -> AspResult<impl ActionResult> {
        results::ok(format!("{} {}", *name, *age))
    }

    #[post("/all/{id}")]
    fn all(
        &self,
        id: FromRoute<u32>,
        #[validate(range(min = 1, max = 100))] page: FromQuery<u32>,
        #[bind(default = "unchecked", validate_default = false)]
        #[validate(length(3))]
        sort: FromQuery<String>,
        stop: CancellationToken,
        user: Body<User>,
    ) -> AspResult<impl ActionResult> {
        results::ok(format!("{} {} {} {} {}", *id, *page, *sort, stop.is_cancelled(), user.name))
    }

    #[query("/search")]
    fn search(&self, user: Body<User>) -> AspResult<impl ActionResult> {
        results::ok(user.name.clone())
    }
}

struct ErrorCode(&'static str);

#[inject]
impl ErrorCode {
    pub fn new() -> Self {
        Self("INVALID")
    }
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    path: String,
    errors: ModelState,
}

/// A factory can use other services, and the request.
#[derive(DependencyInjectableService)]
struct ApiErrors {
    code: Serv<ErrorCode>,
}

impl InvalidModelStateResponseFactory for ApiErrors {
    fn create(&self, context: &HttpContext, model_state: ModelState) -> Box<dyn ActionResult> {
        assert!(!model_state.is_valid());
        let body = ErrorBody { code: self.code.0, path: context.request.path().into_owned(), errors: model_state };
        results::RouteResult::new(body.errors.status_code(), Json(body)).into()
    }
}

async fn start(configure: impl FnOnce(&mut ApplicationBuilder)) -> u16 {
    LOGGER::disable();
    let port = ports::free_port();
    let mut builder = ApplicationBuilder::new("InvalidModelState");
    builder.with_loopback_ip().with_http_port(port).add_controllers();
    builder.configuration.update::<asp_dot_rust::configuration::HyperConfig>(|limits| limits.max_request_body_size = 4096);
    configure(&mut builder);
    tokio::spawn(builder.build().run());
    while TcpStream::connect(("127.0.0.1", port)).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    port
}

async fn start_with_factory() -> u16 {
    start(|builder| {
        builder.service.add_singleton::<ErrorCode>();
        builder.service.add_singleton_as::<dyn InvalidModelStateResponseFactory, ApiErrors>(|service| service);
    })
    .await
}

struct Response {
    status: u16,
    content_type: String,
    body: String,
}

/// Sends `request`, for example `POST /model/user`, and reads until the server closes the connection.
async fn send(port: u16, request: &str, media: &str, body: &str) -> Response {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!("{request} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {media}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    socket.write_all(head.as_bytes()).await.unwrap();
    read(socket).await
}

async fn read(mut socket: TcpStream) -> Response {
    let mut text = String::new();
    timeout(Duration::from_secs(10), socket.read_to_string(&mut text)).await.expect("no response").unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let content_type = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-type: ").map(str::to_owned));
    Response {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        content_type: content_type.unwrap_or_default(),
        body: body.to_owned(),
    }
}

const JSON: &str = "application/json";
const XML: &str = "application/xml";
const FORM: &str = "application/x-www-form-urlencoded";

/// A request, its status, and each invalid field with a part of its message, in the order of the response.
type Case = (&'static str, &'static str, &'static str, u16, &'static [(&'static str, &'static str)]);

const CASES: &[Case] = &[
    // The field of a value with a wrong type
    ("POST /model/user", JSON, r#"{"name":"An","age":"abc"}"#, 422, &[("age", "invalid type: string \"abc\", expected u32")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":-5}"#, 422, &[("age", "expected u32")]),
    ("POST /model/user", JSON, r#"{"name":null,"age":1}"#, 422, &[("name", "invalid type: null")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":1,"address":{"city":"Hue","zip":"x"}}"#, 422, &[("address.zip", "expected u32")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":1,"items":[{"price":1},{"price":"x"}]}"#, 422, &[("items[1].price", "expected f64")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":1,"role":"boss"}"#, 422, &[("role", "unknown variant `boss`")]),
    ("POST /model/user", XML, "<user><name>An</name><age>abc</age></user>", 422, &[("age", "expected u32")]),
    ("POST /model/user", XML, "<user><name>An</name><age>1</age><items><price>1</price></items><items><price>x</price></items></user>", 422, &[("items[1].price", "expected f64")]),
    ("POST /model/user", XML, "<user><name>An</name><age><years>1</years></age></user>", 422, &[("age", "")]),
    ("POST /model/login", FORM, "name=An&age=abc", 422, &[("age", "invalid digit found in string")]),
    // serde names these fields only in its message
    ("POST /model/user", JSON, r#"{"name":"An"}"#, 422, &[("age", "missing field `age`")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":1,"address":{"city":"Hue"}}"#, 422, &[("address.zip", "missing field `zip`")]),
    ("POST /model/user", XML, "<user><name>An</name></user>", 422, &[("age", "missing field `age`")]),
    ("POST /model/login", FORM, "name=An", 422, &[("age", "missing field `age`")]),
    ("POST /model/user", JSON, r#"{"name":"a","name":"b","age":1}"#, 422, &[("name", "duplicate field `name`")]),
    ("POST /model/user", XML, "<user><name>a</name><age>1</age><name>b</name></user>", 422, &[("name", "duplicate field `name`")]),
    ("POST /model/login", FORM, "name=An&age=1&admin=1", 422, &[("admin", "unknown field `admin`")]),
    ("POST /model/strict", JSON, r#"{"name":"An","admin":true}"#, 422, &[("admin", "unknown field `admin`")]),
    ("POST /model/strict", XML, "<login><name>An</name><age>1</age><admin>1</admin></login>", 422, &[("admin", "unknown field `admin`")]),
    // No field: the body is malformed, or the type hides the name
    ("POST /model/user", JSON, r#"{"name":"An","age":}"#, 422, &[("", "expected value")]),
    ("POST /model/user", JSON, r#"{"name":"An","age":1"#, 422, &[("", "EOF while parsing")]),
    ("POST /model/user", JSON, "", 422, &[("", "EOF while parsing")]),
    ("POST /model/user", XML, "<user><name>An</age></user>", 422, &[("", "")]),
    ("POST /model/user", "text/csv", "An,1", 422, &[("", "unsupported Content-Type: text/csv")]),
    ("QUERY /model/search", "text/csv", "An,1", 415, &[("", "unsupported Content-Type: text/csv")]),
    ("POST /model/page", JSON, r#"{"from":"x"}"#, 422, &[("", "expected u32")]),
    // All broken rules, also those of a nested model and of the model itself
    ("POST /model/user", JSON, r#"{"name":"","age":999}"#, 422, &[("name", "length must be between 1 and 80"), ("age", "is not plausible")]),
    (
        "POST /model/user",
        JSON,
        r#"{"name":"","age":1,"address":{"city":"Hue","zip":0},"items":[{"price":-1}]}"#,
        422,
        &[("name", "length"), ("address.zip", "value must be at least 1"), ("", "a member cannot sell")],
    ),
    // Each binder reads its own field
    (
        "POST /model/members",
        JSON,
        r#"{"name":5,"age":"x","address":{"city":"Hue","zip":"y"}}"#,
        422,
        &[("name", "expected a string"), ("age", "expected u32"), ("address.zip", "expected u32")],
    ),
    ("POST /model/members", JSON, r#"{"age":200}"#, 422, &[("name", "missing field `name`"), ("age", "value must be at most 150"), ("address", "missing field `address`")]),
    ("POST /model/members", XML, "<m><name>An</name><age>x</age><address><city>Hue</city></address></m>", 422, &[("age", "expected u32"), ("address.zip", "missing field `zip`")]),
    // A malformed body is one error, however many binders read it
    ("POST /model/members", JSON, r#"{"name":"An","age":}"#, 422, &[("", "expected value")]),
    ("POST /model/members", "text/csv", "An", 422, &[("", "unsupported Content-Type: text/csv")]),
    ("POST /model/fields", FORM, "age=x", 422, &[("name", "missing field `name`"), ("age", "cannot parse form field `age` from `x`")]),
    ("POST /model/fields", FORM, "name=An&age=200", 422, &[("age", "value must be at most 150")]),
    // Every parameter of the action
    (
        "POST /model/all/x?page=0&sort=ab",
        JSON,
        r#"{"name":"An","age":"abc"}"#,
        404,
        &[("id", "cannot parse route parameter `id` from `x`"), ("page", "value must be between 1 and 100"), ("sort", "length must be exactly 3"), ("age", "expected u32")],
    ),
    ("POST /model/all/1", JSON, r#"{"name":"","age":1}"#, 422, &[("page", "missing query parameter `page`"), ("name", "length")]),
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_factory_receives_every_invalid_field() {
    let port = start_with_factory().await;
    for (request, media, body, status, errors) in CASES {
        let response = send(port, request, media, body).await;
        let context = format!("{request} {body}: {}", response.body);
        assert_eq!(response.status, *status, "{context}");
        assert_eq!(response.content_type, "application/json", "{context}");
        let json: serde_json::Value = serde_json::from_str(&response.body).unwrap();
        assert_eq!(json["code"], "INVALID", "{context}");
        assert_eq!(json["errors"].as_object().unwrap().len(), errors.len(), "{context}");
        let mut position = 0;
        for (field, message) in *errors {
            let messages = json["errors"][field].as_array().unwrap_or_else(|| panic!("no error for {field:?}: {context}"));
            assert_eq!(messages.len(), 1, "{context}");
            assert!(messages[0].as_str().unwrap().contains(message), "{field}: {context}");
            // The fields keep the order of the parameters.
            let next = response.body.find(&format!("\"{field}\":[")).unwrap();
            assert!(next > position, "{field}: {context}");
            position = next;
        }
    }
    let response = send(port, "POST /model/all/x?page=0&sort=ab", JSON, r#"{"name":"An","age":1}"#).await;
    assert_eq!(
        response.body,
        r#"{"code":"INVALID","path":"/model/all/x","errors":{"id":["cannot parse route parameter `id` from `x`"],"page":["value must be between 1 and 100"],"sort":["length must be exactly 3"]}}"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn valid_values_do_not_reach_the_factory() {
    for port in [start_with_factory().await, start(|_| {}).await] {
        for (request, media, body, expected) in [
            ("POST /model/user", JSON, r#"{"name":"An","age":1,"address":{"city":"Hue","zip":1}}"#, "An"),
            ("POST /model/login", FORM, "name=An&age=1", "An 1"),
            ("POST /model/members", JSON, r#"{"name":"An","age":1,"address":{"city":"Hue","zip":1}}"#, "An 1 Hue"),
            ("POST /model/fields", FORM, "name=An&age=1", "An 1"),
            // The default of `sort` breaks its rule, but is not checked.
            ("POST /model/all/7?page=2", JSON, r#"{"name":"An","age":1}"#, "7 2 unchecked false An"),
            ("POST /model/all/7?page=2&sort=age", JSON, r#"{"name":"An","age":1}"#, "7 2 age false An"),
        ] {
            let response = send(port, request, media, body).await;
            assert_eq!((response.status, response.body.as_str()), (200, expected), "{request}");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_request_does_not_reach_the_factory() {
    let port = start_with_factory().await;
    // The query is invalid too, but nothing more can be said about a body that is too large.
    let response = send(port, "POST /model/all/1", JSON, "").await;
    assert_eq!((response.status, response.content_type.as_str()), (422, "application/json"));
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = "POST /model/all/1 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n";
    socket.write_all(format!("{head}2000\r\n{}\r\n0\r\n\r\n", " ".repeat(0x2000)).as_bytes()).await.unwrap();
    let response = read(socket).await;
    assert!(response.status == 413 && response.content_type.starts_with("text/plain"), "{} {}", response.status, response.content_type);
    assert_eq!(response.body, "request body exceeds configured limit");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_factory_the_first_error_is_sent_as_text() {
    let port = start(|_| {}).await;
    for (request, media, body, status, errors) in CASES {
        let response = send(port, request, media, body).await;
        let context = format!("{request} {body}: {}", response.body);
        assert_eq!(response.status, *status, "{context}");
        assert!(response.content_type.starts_with("text/plain"), "{context}: {}", response.content_type);
        assert!(response.body.contains(errors[0].1), "{context}");
        for (_, message) in errors.iter().skip(1).filter(|(_, message)| !errors[0].1.contains(message)) {
            assert!(!response.body.contains(message), "{context}");
        }
    }
    for (request, media, body, text) in [
        ("POST /model/user", JSON, r#"{"name":"An","age":"abc"}"#, "failed to deserialize body: invalid type: string \"abc\", expected u32 at line 1 column 24"),
        ("POST /model/user", JSON, r#"{"name":"","age":999}"#, "name: length must be between 1 and 80"),
        ("POST /model/members", JSON, r#"{"name":"An","age":"x"}"#, "failed to deserialize body: field `age`: invalid type: string \"x\", expected u32 at line 1 column 22"),
        ("POST /model/login", FORM, "name=An&age=abc", "failed to deserialize body: invalid digit found in string"),
    ] {
        assert_eq!(send(port, request, media, body).await.body, text);
    }

    // The response does not wait for a body that cannot change it.
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    socket.write_all(b"POST /model/all/x HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 4000\r\n\r\n").await.unwrap();
    let mut start = [0; 12];
    timeout(Duration::from_secs(5), socket.read_exact(&mut start)).await.expect("the server waits for the body").unwrap();
    assert_eq!(&start, b"HTTP/1.1 404");
}

#[test]
fn a_model_state_collects_errors_in_their_order() {
    let mut model_state = ModelState::default();
    assert!(model_state.is_valid());
    assert!(ModelState::default().into_result().is_ok());
    model_state.check(Ok(()));
    model_state.check(Rule::length("abc", "name", 2));
    model_state.add_model_error("age", "is odd");
    model_state.add_model_error("name", "is taken");
    assert!(!model_state.is_valid());
    assert_eq!(model_state.status_code(), 422);
    assert_eq!(serde_json::to_string(&model_state).unwrap(), r#"{"name":["length must be exactly 2","is taken"],"age":["is odd"]}"#);
    let fields: Vec<_> = model_state.errors().iter().map(|error| (error.field(), error.message().into_owned())).collect();
    assert_eq!(fields, [("name", "length must be exactly 2".to_owned()), ("age", "is odd".into()), ("name", "is taken".into())]);

    // The error of `validate` shows its first error, and gives all of them to another model.
    let error = model_state.into_result().unwrap_err();
    assert_eq!(error.to_string(), "name: length must be exactly 2");
    let mut outer = ModelState::default();
    outer.add_model_error("", "outer");
    outer.check(Err(error));
    assert_eq!(serde_json::to_string(&outer).unwrap(), r#"{"":["outer"],"name":["length must be exactly 2","is taken"],"age":["is odd"]}"#);
}
