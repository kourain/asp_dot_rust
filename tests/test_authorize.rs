//! Basic and JWT authorize middleware: parse header and store AuthUser under "user".
mod ports;

use asp_dot_rust::{
    ApplicationBuilder, api_controller,
    configuration::JwtAuthConfiguration,
    controller::{ActionResult, allow_anonymous, attr, get, results},
    http_context::{HttpContext, USER_CONTEXT_KEY},
    logging::LOGGER,
    macros::{controller, controller_inject, controller_route},
    middleware::AuthUser,
    third_party::http::StatusCode,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use jsonwebtoken::{EncodingKey, Header, encode};
use ports::free_port;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::Duration,
};

api_controller!(pub AuthController {});
#[controller_route]
#[controller_inject]
impl AuthController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/whoami")]
    pub async fn whoami(&mut self) -> impl ActionResult {
        results::ok(user_of(&self.http_context))
    }

    #[get("/public")]
    #[allow_anonymous]
    pub async fn public(&mut self) -> impl ActionResult {
        results::ok(user_of(&self.http_context))
    }

    // the long form of #[allow_anonymous]
    #[get("/public/attr")]
    #[attr(anonymous = true)]
    pub async fn public_attr(&mut self) -> impl ActionResult {
        results::ok(user_of(&self.http_context))
    }
}

api_controller!(pub PublicController {});
#[controller("open")]
#[allow_anonymous]
impl PublicController {
    fn new(http_context: HttpContext) -> Self {
        Self { http_context }
    }

    #[get("/whoami")]
    pub async fn whoami(&mut self) -> impl ActionResult {
        results::ok(user_of(&self.http_context))
    }

    #[get("/private")]
    #[attr(anonymous = false)]
    pub async fn private(&mut self) -> impl ActionResult {
        results::ok(user_of(&self.http_context))
    }
}

async fn whoami(ctx: &mut HttpContext) {
    ctx.response.status_code = StatusCode::OK;
    ctx.response.body = user_of(ctx).into_bytes();
}

fn user_of(ctx: &HttpContext) -> String {
    match ctx.get_item::<AuthUser>(USER_CONTEXT_KEY) {
        Some(user) => format!("{}:{}", user.scheme, user.name),
        None => "none".to_string(),
    }
}

fn wait_ready(port: u16) {
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("server on port {port} did not start");
}

fn http_get(port: u16, path: &str, auth: Option<&str>) -> (u16, String) {
    let (status, _, body) = http_get_with_challenge(port, path, auth);
    (status, body)
}

fn http_get_with_challenge(port: u16, path: &str, auth: Option<&str>) -> (u16, Option<String>, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let auth_line = auth.map(|a| format!("Authorization: {a}\r\n")).unwrap_or_default();
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{auth_line}Connection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let challenge = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("www-authenticate"))
        .map(|(_, value)| value.trim().to_string());
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").trim().to_string();
    (status, challenge, body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anonymous_endpoints_answer_without_valid_credentials() {
    LOGGER::disable();
    let key = b"test-secret-key-32-chars-minimum!";
    let expires = (time::UtcDateTime::now() + time::SignedDuration::hours(1)).unix_timestamp();
    let claims = json!({ "sub": "bob", "iss": "test-issuer", "aud": "test-audience", "exp": expires });
    let token = encode(&Header::default(), &claims, &EncodingKey::from_secret(key).unwrap()).unwrap();

    for (is_basic, valid, user) in [
        (true, format!("Basic {}", BASE64.encode(b"alice:secret")), "Basic:alice"),
        (false, format!("Bearer {token}"), "Bearer:bob"),
    ] {
        let port = free_port();
        let mut builder = ApplicationBuilder::new("anonymous_test");
        builder.with_loopback_ip().with_http_port(port);
        builder.configuration.insert::<JwtAuthConfiguration>(|value| {
            value.secret_key = String::from_utf8(key.to_vec()).unwrap();
            value.token_issuer = "test-issuer".to_string();
            value.token_audience = "test-audience".to_string();
        });
        builder.add_controllers();
        let mut app = builder.build();
        if is_basic { app.use_authorize_basic() } else { app.use_authorize_bearer() };
        app.map_get("/health", whoami).with_metadata("anonymous", true);
        app.map("/any", whoami).with_metadata("anonymous", true);
        app.map_get("/off", whoami).with_metadata("anonymous", false);
        app.map_get("/text", whoami).with_metadata("anonymous", "true");
        app.map_get("/plain", whoami);
        tokio::spawn(app.run());
        wait_ready(port);

        for path in ["/health", "/any", "/public", "/public/attr", "/open/whoami"] {
            for authorization in [None, Some("Basic !!!"), Some("Bearer not-a-jwt"), Some("Digest x")] {
                let answer = http_get_with_challenge(port, path, authorization);
                assert_eq!(answer, (200, None, "none".to_string()), "{path} {authorization:?}");
            }
            assert_eq!(http_get(port, path, Some(&valid)), (200, user.to_string()), "{path}");
        }
        for path in ["/off", "/text", "/plain", "/whoami", "/open/private"] {
            let (status, challenge, _) = http_get_with_challenge(port, path, None);
            assert!(status == 401 && challenge.is_some(), "{path}: {status} {challenge:?}");
            assert_eq!(http_get(port, path, Some(&valid)), (200, user.to_string()), "{path}");
        }
        assert_eq!(http_get(port, "/missing", None).0, 401);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn basic_auth_stores_user() {
    LOGGER::disable();
    let port = free_port();
    let mut builder = ApplicationBuilder::new("basic_auth_test");
    builder.with_loopback_ip().with_http_port(port);
    builder.add_controllers();
    let mut app = builder.build();
    app.use_authorize_basic();
    tokio::spawn(app.run());
    wait_ready(port);

    let (status, _) = http_get(port, "/whoami", None);
    assert_eq!(status, 401);

    for authorization in [None, Some("Bearer token"), Some("Basic !!!")] {
        let (status, challenge, _) = http_get_with_challenge(port, "/whoami", authorization);
        assert_eq!(status, 401);
        assert_eq!(challenge.as_deref(), Some(r#"Basic realm="Restricted", charset="UTF-8""#), "{authorization:?}");
    }

    let credentials = BASE64.encode(b"alice:secret");
    let (status, challenge, body) = http_get_with_challenge(port, "/whoami", Some(&format!("Basic {credentials}")));
    assert_eq!(status, 200);
    assert!(challenge.is_none());
    assert_eq!(body, "Basic:alice");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn jwt_auth_stores_user() {
    LOGGER::disable();
    let port = free_port();
    let mut builder = ApplicationBuilder::new("jwt_auth_test");
    builder.with_loopback_ip().with_http_port(port);
    builder.configuration.insert::<JwtAuthConfiguration>(|value| {
        value.secret_key = "test-secret-key-32-chars-minimum!".to_string();
        value.token_expiration_seconds = 3600;
        value.token_issuer = "test-issuer".to_string();
        value.token_audience = "test-audience".to_string();
    });
    builder.add_controllers();
    let mut app = builder.build();
    app.use_authorize_bearer();
    tokio::spawn(app.run());
    wait_ready(port);

    let (status, _) = http_get(port, "/whoami", None);
    assert_eq!(status, 401);

    for (authorization, expected) in [
        (None, "Bearer"),
        (Some("Basic YTpi"), "Bearer"),
        (Some("Bearer not-a-jwt"), r#"Bearer error="invalid_token""#),
    ] {
        let (status, challenge, _) = http_get_with_challenge(port, "/whoami", authorization);
        assert_eq!(status, 401);
        assert_eq!(challenge.as_deref(), Some(expected), "{authorization:?}");
    }

    let now = time::UtcDateTime::now();
    let valid = json!({
        "sub": "bob",
        "iss": "test-issuer",
        "aud": "test-audience",
        "nbf": (now - time::SignedDuration::hours(1)).unix_timestamp(),
        "exp": (now + time::SignedDuration::hours(1)).unix_timestamp(),
    });
    let bearer = |claims: &serde_json::Value| {
        let key = EncodingKey::from_secret(b"test-secret-key-32-chars-minimum!").unwrap();
        format!("Bearer {}", encode(&Header::default(), claims, &key).unwrap())
    };
    let (status, body) = http_get(port, "/whoami", Some(&bearer(&valid)));
    assert_eq!(status, 200);
    assert_eq!(body, "Bearer:bob");

    for (claim, value) in [
        ("iss", None),
        ("aud", None),
        ("exp", None),
        ("iss", Some(json!("other-issuer"))),
        ("aud", Some(json!("other-audience"))),
        ("nbf", Some(json!((now + time::SignedDuration::minutes(30)).unix_timestamp()))),
    ] {
        let mut claims = valid.clone();
        match &value {
            Some(value) => claims[claim] = value.clone(),
            None => _ = claims.as_object_mut().unwrap().remove(claim),
        }
        let (status, _) = http_get(port, "/whoami", Some(&bearer(&claims)));
        assert_eq!(status, 401, "{claim}: {value:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_fails_without_a_private_secret_key() {
    LOGGER::disable();
    for secret_key in [None, Some("")] {
        let mut builder = ApplicationBuilder::new("jwt_secret_test");
        builder.with_loopback_ip().with_http_port(free_port());
        builder.configuration.insert::<JwtAuthConfiguration>(|value| {
            if let Some(secret_key) = secret_key {
                value.secret_key = secret_key.to_string();
            }
        });
        let mut app = builder.build();
        app.use_authorize_bearer();
        let mut run = tokio::spawn(app.run());
        let result = tokio::time::timeout(Duration::from_secs(2), &mut run).await;
        run.abort();
        let panic = result.expect("the server must not start").expect_err("run() must panic").into_panic();
        let message = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string())).unwrap();
        assert!(message.contains("JwtAuthConfiguration.secret_key"), "{message}");
    }
}
