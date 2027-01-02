# Model binding

Action methods may take binder parameters. The `#[controller_route]` macro resolves them before the action runs. The parameter name is the key used for path and query lookup.

## Binders

| Binder | Source | Missing / parse fail |
| --- | --- | --- |
| `FromRoute<T>` | `request.route_values()` | HTTP 404 |
| `FromQuery<T>` | `request.query_values()` | HTTP 422 |
| `FromOptionQuery<T>` | `request.query_values()` | Alias of `FromQuery<Option<T>>`. Missing gives `None`. A supplied value that does not parse is HTTP 422, with or without `#[validate(...)]`. |
| `FromBody<T>` | one field of the JSON / XML body | HTTP 422 for a missing or invalid field, 408 for a read timeout, 413 for a body over the limit, 400 for other read failures. See the `QUERY` exceptions below. |
| `FromOptionBody<T>` | one field of the JSON / XML body | Alias of `FromBody<Option<T>>`. Missing or `null` gives `None`, and so does an empty body. |
| `FromForm<T>` | one field of the form body | Same as `FromBody<T>`. |
| `FromOptionForm<T>` | one field of the form body | Alias of `FromForm<Option<T>>`. Missing gives `None`. A supplied value that does not parse is HTTP 422. |
| `Body<T>` | the whole body | HTTP 422 for invalid data, 408 for a read timeout, 413 for a body over the limit, 400 for other read failures. |
| `Form<T>` | the whole form body | Same as `Body<T>`. |

`FromRoute`, `FromQuery`, `FromForm`, `FromBody` and their `FromOption...` aliases bind **one value** and the argument name is its key. `Body` and `Form` bind the **whole** body into a DTO (or raw text).

### Optional values

Use `#[bind]` on a route, query, form or body field to select its request key and supply a default.

```rust
#[get("/search")]
fn search(
    &self,
    #[bind(name = "abcd", default = "aaaa", validate_default = false)]
    #[validate(length(2))] _code2: FromQuery<String>,
) -> impl ActionResult {
    results::ok(_code2.into_inner())
}
```

Omitting `abcd` returns `aaaa`. Supplying `?abcd=xy` returns `xy`. Supplying
`?abcd=aaaa` returns HTTP 422 because the rule applies to every supplied value.
`validate_default` defaults to `true`, so omitting that option also checks the fallback.

Each option may be given independently. The default is a Rust expression evaluated when
the field is absent, for example `default = 10` for `FromQuery<u32>`. String literal
defaults can be used directly for `String` and `Option<String>`. An empty query or
form value and an explicit JSON `null` count as supplied. Binding errors propagate normally.
Route defaults apply after a route matches. Use a second route pattern to match a URL without the segment.

`FromOptionQuery<T>`, `FromOptionForm<T>` and `FromOptionBody<T>` are type aliases of `FromQuery<Option<T>>`, `FromForm<Option<T>>` and `FromBody<Option<T>>`, so the two spellings are the same type and the macro treats them the same. Because they are aliases, they cannot be used as a constructor or a pattern (write `FromQuery(Some(1))`).

A route parameter is always present. `FromRoute<T>::bind` requires `T: FromParamValue`. Rust rejects `FromRoute<std::option::Option<T>>` because the standard `Option<T>` does not implement that trait. The error is reported on the parameter in the action signature and explains that a route parameter cannot be optional. A type of your own named `Option` that implements `FromStr` is a different type and is accepted.

An optional value that is there must still parse: `?limit=abc` is HTTP 422 for `FromOptionQuery<u32>`, it never becomes `None`. For `FromOptionBody<T>` a `null` is `None`.

Supported `T` for route/query: every type that implements `std::str::FromStr` (`FromParamValue` is implemented for all of them): `String`, integers, floats, `bool`, `char`, `uuid::Uuid`, `ulid::Ulid`, `std::net::IpAddr` and your own types. A type that cannot implement `FromStr` can implement `FromParamValue` directly (but not both).

### Value syntax

- **Path values** are percent-decoded after the route matched, so `/users/a%20b` binds `a b` and an encoded `%2F` stays inside its segment. A value that is not valid UTF-8 after decoding is HTTP 404 for `FromRoute`.
- **Query keys and values** are decoded as form data: `+` is a space, `%2B` is a plus. A value that is not valid UTF-8 after decoding is HTTP 422 for both query binders. It is never replaced by a placeholder character or turned into `None`. A key that is not valid UTF-8 cannot match a parameter name and is ignored.
- **A key without `=` has an empty value** (`?debug` and `?debug=` are the same). It can be used as a flag: `bool` reads an empty value as `true`, so `FromOptionQuery<bool>` is `Some(true)` for `?debug` and `None` when the key is absent, and `.flag()` gives `true` / `false` (`FromOptionQuery<bool>` and `FromOptionForm<bool>` have it). `String` accepts `""`, every other type rejects it with HTTP 422.

> **Warning: a repeated query key keeps only its last value.** `?id=1&id=2` binds `2` and drops `1` without an error, for `FromQuery<T>`, `FromForm<T>` and their `FromOption...` aliases alike. To inspect repeated keys, read `http_context.request.uri.query()` for query parameters or the buffered request body for form fields.

An action may have any number of body binders, but they must read the same kind of body: form binders (`FromForm`, `Form`) cannot be mixed with body binders (`FromBody`, `Body`), the macro reports that at compile time.

## Action field validation

Place a rule on a `FromRoute`, `FromQuery`, `FromForm` or `FromBody` action field. Optional query, form and body fields skip validation for `None` and validate the inner value for `Some`.

```rust
#[get("/search")]
fn search(
    &self,
    #[validate(length(1, 80))] term: FromQuery<String>,
    #[validate(range(min = 1, max = 100))] limit: FromQuery<u8>,
    #[validate(range(min = -10, max = 10))] offset: FromOptionQuery<i8>,
    #[validate(range(min = 0.0, max = 1.0))] score: FromOptionQuery<f64>,
) -> impl ActionResult {
    results::ok(format!("{} {} {:?} {:?}", *term, *limit, *offset, *score))
}
```

`length(6)` requires exactly six Unicode scalar values in the decoded string. `length(1, 80)` accepts lengths from 1 through 80. Named bounds such as `length(max = 80)` and `length(min = 1, max = 80)` also work. `range` compares values in the parameter's numeric type and requires a finite floating-point value.

The controller macro calls `ControllerActionFieldValidate::rule(value, field, arguments)` for each annotated parameter. To add a rule, implement a local extension trait for `ControllerActionFieldValidate` and bring it into the controller's scope. The function borrows the parsed value, receives the field name, and returns `Result<(), ValidationError>`. A single positional argument is passed directly, multiple positional arguments as a tuple, and named bounds as `controller::validation::ValidateBounds`.

Use `min(n)` and `max(n)` for inclusive numeric limits. A successfully parsed route value that fails a rule returns HTTP 422.

An absent optional field skips validation. A supplied field, including an empty value, must parse and satisfy its rule. Failures return HTTP 422 with the parameter name before the action runs.

## Body and form

### One field: `FromBody<T>` / `FromForm<T>`

```rust
#[post("/users")]
fn create(&mut self, name: FromBody<String>, age: FromBody<u32>, nick: FromBody<Option<String>>) -> impl ActionResult { /* ... */ }

#[post("/login")]
fn login(&mut self, user: FromForm<String>, remember: FromForm<bool>) -> impl ActionResult { /* ... */ }
```

| Binder | Reads | `T` |
| --- | --- | --- |
| `FromBody<T>` | member `name` of the top-level JSON object, or child element `name` of the XML root element | any serde `Deserialize` type |
| `FromForm<T>` | field `name` of `application/x-www-form-urlencoded` | any `FromParamValue` (every `FromStr` type) |

- `FromBody` accepts `application/json`, `text/json`, `application/xml`, `text/xml` and types with a suffix, such as `application/problem+json` and `application/atom+xml`. `FromForm` accepts `application/x-www-form-urlencoded`. Both ignore parameters and compare media types case-insensitively. When the media type is missing or empty (for example, `Content-Type: ;charset=utf-8`), `FromBody` assumes JSON and `FromForm` assumes URL-encoded form data.
- A missing required field is HTTP 422. Both `FromForm<Option<U>>` and `FromBody<Option<U>>` bind a missing field as `None`. A JSON `null` also binds as `None` for an optional body field. A field of the wrong type, a body that is not an object, and a Content-Type mismatch are HTTP 422.
- Form values are decoded like query values: `+` is a space, `%2B` is a plus, a key without `=` is an empty value (`bool` reads it as `true`) and a value that is not valid UTF-8 is HTTP 422.
- Use `#[validate(...)]` for an individual field and `Validate` for a whole `Body<Dto>` or `Form<Dto>`.

> `FromForm` parses the last occurrence of a key. For a repeated scalar field, `FromBody` parses each occurrence and returns the last value. For example, `{"age":"x","age":2}` returns HTTP 422 for `FromBody<u32>`.

Each field binder searches the buffered body for its argument. For many fields prefer one DTO binder.

### The whole body: `Body<T>` / `Form<T>`

| `T` | Behaviour |
| --- | --- |
| `String`, including aliases and qualified paths | Reads raw UTF-8 text after checking the media type. |
| Other deserializable types | `Body` uses JSON or XML. `Form` uses form-urlencoded deserialization. |

For `Body<T>`, the serde path accepts `application/json`, `text/json`, `application/xml`, `text/xml`, `application/*+json` and `application/*+xml`. A missing or empty media type defaults to JSON. The raw `Body<String>` path additionally accepts `text/plain` and assumes plain text when the media type is missing or empty. For either binder, a type alias of `String` and `std::string::String` also select raw text. Call `bind_serde` explicitly to deserialize a string.

`Form<T>` accepts `application/x-www-form-urlencoded` and also attempts binding when the header is missing or the media type is empty.

## DTO validation

Derive or implement `Validate` on a DTO to run its rules in every controller action that accepts it through `Body<T>` or `Form<T>`. The router calls `validate()` after deserialization and before invoking the action. A DTO with only `Deserialize` proceeds directly to the action. Calling `bind_serde` directly performs deserialization alone.

```rust
use asp_dot_rust::prelude::*;

#[derive(serde::Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
#[validate(custom = passwords_match)]
struct SignUp {
    #[validate(length(1, 80))]
    user_name: String,
    #[validate(range(min = 18, max = 150))]
    age: Option<u32>,
    password: String,
    repeat_password: String,
    #[validate(nested)]
    addresses: Vec<Address>,
}

#[derive(serde::Deserialize, Validate)]
struct Address {
    #[validate(length(5))]
    zip: String,
}

fn passwords_match(sign_up: &SignUp) -> Result<(), ValidationError> {
    if sign_up.password == sign_up.repeat_password {
        Ok(())
    } else {
        Err(ValidationError::new("repeatPassword", "must match the password"))
    }
}
```

| Attribute | Meaning |
| --- | --- |
| `#[validate(length(1, 80))]` on a field | A [rule of an action field](#action-field-validation), built in or your own. Separate several with a comma. `None` skips them. |
| `#[validate(nested)]` on a field | Runs the `Validate` of its type, also in an `Option`, `Vec` or `Box`. |
| `#[validate(custom = function)]` on the struct | Calls `fn(&Self) -> Result<(), ValidationError>`, for rules that compare fields. |

The derive checks every rule and names a field as the client does, such as `userName` or `addresses[1].zip`. It reads `rename`, `rename_all` and `flatten` of `#[serde(...)]` for that. It supports structs with named fields.

### Implementing `Validate` yourself

`validate()` can return the first error with `?`, or collect all of them in a `ModelState`. The [response of your application](#your-own-error-response) then contains every broken rule. The text response shows only the first one.

```rust
use asp_dot_rust::prelude::*;

impl Validate for CreateUser {
    fn validate(&self) -> Result<(), ValidationError> {
        let mut model_state = ModelState::default();
        model_state.check(ControllerActionFieldValidate::length(&self.name, "name", (1, 80)));
        if self.age > 150 {
            model_state.add_model_error("age", "is not plausible");
        }
        model_state.into_result()
    }
}
```

For a nested model, `model_state.check_nested("address", self.address.validate())` puts the path in front of its errors, as in `address.zip`. An empty name stands for the whole model.

## Example

```rust
use asp_dot_rust::prelude::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct CreateUser {
    name: String,
    age: u32,
}

impl Validate for CreateUser {
    fn validate(&self) -> Result<(), ValidationError> {
        if self.name.chars().count() > 80 {
            return Err(ValidationError::new("name", "maximum length is 80"));
        }
        Ok(())
    }
}

asp_dot_rust::api_controller!(UsersController {});

#[controller_route("users")]
#[controller_inject]
impl UsersController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/{id}")]
    pub async fn show(
        &mut self,
        id: FromRoute<u32>,
        verbose: FromOptionQuery<bool>,
    ) -> impl ActionResult {
        results::ok(format!("user {}, verbose={:?}", *id, *verbose))
    }

    #[get("/search")]
    pub async fn search(&mut self, q: FromQuery<String>) -> impl ActionResult {
        results::ok(format!("q={}", *q))
    }

    #[post("/")]
    pub async fn create(&mut self, body: Body<CreateUser>) -> impl ActionResult {
        results::ok(format!("created {}", body.name))
    }

    #[post("/raw")]
    pub async fn raw(&mut self, body: Body<String>) -> impl ActionResult {
        results::ok(body.into_inner())
    }
}
```

## Errors

Binding ends at the first error, and the router writes its `BindError` message as `text/plain`. Route parameter errors return 404. Invalid query, body or form values normally return 422. To change the format, or to report all errors, [create the response yourself](#your-own-error-response).

When a body or form binder reads past the [request body limit](./routing.md#request-body-limit-per-route), it returns `BindError::PayloadTooLarge` (413). This includes chunked uploads without a declared length. Exceeding the [body read timeout](./hyper_server.md#upload-timeouts) returns `BindError::RequestTimeout` (408). Other read failures, such as a dropped connection, map to `BindError::BodyRead` (400).

For a matched HTTP `QUERY` action, the router returns 400 before binding if the media type is missing or empty. An unsupported media type reported by a binder on `QUERY` returns 415.

### Your own error response

Implement `InvalidModelStateResponseFactory`, the counterpart of `ApiBehaviorOptions.InvalidModelStateResponseFactory` in ASP.NET Core, and register it before `build()`.

```rust
use asp_dot_rust::{controller::results::Json, macros::DependencyInjectableService, prelude::*};

#[derive(serde::Serialize)]
struct ErrorBody {
    code: &'static str,
    errors: ModelState,
}

#[derive(DependencyInjectableService)]
struct ApiErrors;

impl InvalidModelStateResponseFactory for ApiErrors {
    fn create(&self, _: &HttpContext, model_state: ModelState) -> Box<dyn ActionResult> {
        results::bad_request(Json(ErrorBody { code: "INVALID", errors: model_state })).into()
    }
}

builder.service.add_singleton_as::<dyn InvalidModelStateResponseFactory, ApiErrors>(|service| service);
```

A request with two wrong values then gets one response:

```json
{"code":"INVALID","errors":{"name":["length must be between 1 and 80"],"age":["is not plausible"]}}
```

The factory is an ordinary service, so it can use other services. It also receives the request. `ModelState` serializes as an object with the messages of each field. For your own messages, read `errors()`: each `BindError` has a `field()` and a `message()`, and its variant tells what is wrong. `status_code()` is the status that the router would send. Wrap the body in `Json`, because a field name such as `items[1].price` is not valid in XML.

With a factory, the router binds and checks every parameter of the action, so it reads the body even when a query value is already wrong. These rules apply to the names and the number of errors:

- A field of `Body<T>`, `Form<T>` or `FromBody<T>` is named by its path in the document, such as `address.zip` or `items[1].price`.
- One body reports one value with a wrong type, because serde stops there. `validate()` runs only when all types are right. The `FromBody<T>` parameters of an action are read separately, so each one can report an error.
- The name is empty for a body that is malformed or has an unsupported media type. It can also be empty for a type with `#[serde(flatten)]`, `#[serde(tag = "...")]` or `#[serde(untagged)]`, which hide their fields.

A body that is too large, too slow or cut off is a failure of the request, not an invalid value. The factory does not see it.

## Body buffering (multiple reads)

Use `request.body.read_exact(n).await` to read a fixed-size prefix. It reads across HTTP frames until it has exactly `n` bytes. If the body ends early, it returns an `io::Error` with kind `UnexpectedEof`. A size of zero returns an empty vector immediately.

This works with buffering disabled. For example, if the first frame contains 100 bytes and the second contains 500, `read_exact(300)` consumes 100 bytes from the first and 200 from the second. The remaining 300 bytes are available to the next byte or frame read.

Enable buffering before reading if you need to read the same bytes again.

```rust
self.http_context.request.enable_buffering();
let first = self.http_context.request.body.read_to_end().await.unwrap();
self.http_context.request.seek_body(0).unwrap();
let second = self.http_context.request.body.read_to_end().await.unwrap();
assert_eq!(first, second);
```

- `enable_buffering()` starts caching at the current position. Calling it again preserves the cache and cursor. Bytes consumed before the first call cannot be replayed.
- `body.read(&mut dst).await` returns the number of bytes copied. After a rewind it returns cached bytes first. Loop to fill a larger destination. A zero count for a nonempty destination indicates EOF.
- `seek_body(0)` resets the read position. Before EOF, seeking beyond the cached prefix or relative to the end returns an error. After EOF, seeking beyond the end is allowed and reads return zero bytes.
- The body binders (`FromBody`, `FromForm`, `Body`, `Form`) buffer the body on first use, read it from the start and rewind it to `0` afterwards. Several binders can read the same body and the action can still read it itself, no manual `seek_body(0)` is needed.
- `request.body.buffered()` exposes the cached bytes. `as_buffered_slice()` returns `None` until buffering is enabled. If a read fails while buffering, replay returns the cached prefix and then the same underlying error.

For standalone streams, wrap the source with `asp_dot_rust::utils::BufferStream::new(source)`. A Tokio `TcpStream` uses `AsyncReadExt` for reads. A Hyper `Incoming` supports byte reads and HTTP frame reads. Call `enable_buffering()` before the first read you want to replay. Both then support `seek(std::io::SeekFrom::Start(0))` and expose the cached prefix through `buffered()`.
