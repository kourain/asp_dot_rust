use crate::{
    Application, AspResult, dependency_injection::DependencyInjectableMiddleware, http_context::{HttpContext, HttpHeaderExt, USER_CONTEXT_KEY}, middleware::{AuthUser, Middleware, MiddlewareNext}, services::service_provider::ServiceProviderScope,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

const BASIC_SCHEME: &str = "Basic";
pub struct BasicAuthorizeMiddleware {
    next: MiddlewareNext,
}

#[async_trait::async_trait]
impl DependencyInjectableMiddleware for BasicAuthorizeMiddleware {
    async fn inject(_service_scope: &ServiceProviderScope, next: MiddlewareNext) -> Self {
        Self { next }
    }
}

#[async_trait::async_trait]
impl Middleware for BasicAuthorizeMiddleware {
    async fn inject_invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        {
            match parse_basic(http_context) {
                Ok(user) => http_context.set_item(USER_CONTEXT_KEY, user),
                Err(()) if super::allows_anonymous(http_context) => {}
                Err(()) => {
                    write_unauthorized(http_context);
                    return Ok(());
                }
            };
        }
        self.next.next_async(http_context).await
    }
}

/// Decode `Authorization: Basic base64(username:password)` into `AuthUser`.
fn parse_basic(http_context: &HttpContext) -> Result<AuthUser, ()> {
    let auth_header = http_context.request.headers.authorization().ok_or(())?;
    let mut parts = auth_header.splitn(2, char::is_whitespace);
    let scheme = parts.next().ok_or(())?;
    let token = parts.next().map(str::trim).filter(|s| !s.is_empty()).ok_or(())?;
    if !scheme.eq_ignore_ascii_case(BASIC_SCHEME) {
        return Err(());
    }
    let decoded = BASE64.decode(token.as_bytes()).map_err(|_| ())?;
    let credentials = String::from_utf8(decoded).map_err(|_| ())?;
    let (username, password) = credentials.split_once(':').ok_or(())?;
    if username.is_empty() {
        return Err(());
    }
    Ok(AuthUser {
        scheme: BASIC_SCHEME.to_string(),
        name: username.to_string(),
        password: password.to_string(),
        claims: None,
    })
}

fn write_unauthorized(http_context: &mut HttpContext) {
    http_context.response.status_code = http::StatusCode::UNAUTHORIZED;
    http_context.response.headers.insert_str(http::header::WWW_AUTHENTICATE, r#"Basic realm="Restricted", charset="UTF-8""#);
    http_context.response.body = http::StatusCode::UNAUTHORIZED.canonical_reason().unwrap_or("Unauthorized").as_bytes().to_vec();
}
impl Application {
    /// Require HTTP Basic authentication. On success, stores `AuthUser` under `"user"`.
    /// A controller action with the attribute `anonymous = true` is also reached without credentials, and then has no user.
    pub fn use_authorize_basic(&mut self) -> &mut Self {
        self.use_factory(|next| BasicAuthorizeMiddleware { next });
        self
    }
}
