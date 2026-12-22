use crate::{
    Application,
    configuration::JwtAuthConfiguration,
    dependency_injection::CfgRequire,
    http_context::{HttpContext, HttpHeaderExt, USER_CONTEXT_KEY},
    macros::middleware,
    AspResult,
    middleware::{AuthUser, MiddlewareNext},
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde_json::Value as JsonValue;

pub struct JwtAuthorizeMiddleware {
    next: MiddlewareNext,
    jwt_config: CfgRequire<JwtAuthConfiguration>,
}

const BEARER_SCHEME: &str = "Bearer";

#[middleware]
impl JwtAuthorizeMiddleware {
    pub fn new(next: MiddlewareNext, jwt_config: CfgRequire<JwtAuthConfiguration>) -> Self {
        Self { next, jwt_config: jwt_config }
    }

    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        {
            match parse_jwt(http_context, &self.jwt_config) {
                Ok(user) => http_context.set_item(USER_CONTEXT_KEY, user),
                Err(()) => {
                    write_unauthorized(http_context);
                    return Ok(());
                }
            };
        }
        self.next.next_async(http_context).await
    }
}

/// Validate `Authorization: Bearer <jwt>` with `JwtAuthConfiguration` and build `AuthUser`.
fn parse_jwt(http_context: &HttpContext, config: &JwtAuthConfiguration) -> Result<AuthUser, ()> {
    let auth_header = http_context.request.headers.authorization().ok_or(())?;
    let mut parts = auth_header.splitn(2, char::is_whitespace);
    let scheme = parts.next().ok_or(())?;
    let token = parts.next().map(str::trim).filter(|s| !s.is_empty()).ok_or(())?;
    if !scheme.eq_ignore_ascii_case(BEARER_SCHEME) {
        return Err(());
    }

    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[config.token_issuer.as_str()]);
    validation.set_audience(&[config.token_audience.as_str()]);
    // jsonwebtoken compares iss and aud only when the token has them, so require both.
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    validation.validate_nbf = true;

    let key = DecodingKey::from_secret(config.secret_key.as_bytes()).ok().ok_or(())?;
    let data = decode::<JsonValue>(token, &key, &validation).map_err(|_| ())?;
    let claims = data.claims;
    let name = claims
        .get("sub")
        .and_then(|v| v.as_str())
        .or_else(|| claims.get("name").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();

    Ok(AuthUser {
        scheme: BEARER_SCHEME.to_string(),
        name,
        password: String::new(),
        claims: Some(claims),
    })
}

fn write_unauthorized(http_context: &mut HttpContext) {
    http_context.response.status_code = http::StatusCode::UNAUTHORIZED;
    http_context.response.body = http::StatusCode::UNAUTHORIZED.canonical_reason().unwrap_or("Unauthorized").as_bytes().to_vec();
}

impl Application {
    /// Alias for `use_authorize_jwt`.
    pub fn use_authorize_bearer(&mut self) -> &mut Self {
        self.use_middleware::<JwtAuthorizeMiddleware>();
        self
    }
}
