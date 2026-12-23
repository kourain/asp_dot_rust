use crate::{
    Application,
    configuration::{JwtAuthConfiguration, PLACEHOLDER_SECRET_KEY},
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
const CHALLENGE: &str = "Bearer";
const INVALID_TOKEN_CHALLENGE: &str = r#"Bearer error="invalid_token""#;

#[middleware]
impl JwtAuthorizeMiddleware {
    pub fn new(next: MiddlewareNext, jwt_config: CfgRequire<JwtAuthConfiguration>) -> Self {
        assert!(
            !matches!(jwt_config.secret_key.as_str(), "" | PLACEHOLDER_SECRET_KEY),
            "use_authorize_bearer() needs a private JwtAuthConfiguration.secret_key: anyone can sign a token with the default one"
        );
        Self { next, jwt_config }
    }

    pub async fn invoke_async(&self, http_context: &mut HttpContext) -> AspResult {
        {
            match parse_jwt(http_context, &self.jwt_config) {
                Ok(user) => http_context.set_item(USER_CONTEXT_KEY, user),
                Err(_) if super::allows_anonymous(http_context) => {}
                Err(challenge) => {
                    write_unauthorized(http_context, challenge);
                    return Ok(());
                }
            };
        }
        self.next.next_async(http_context).await
    }
}

/// Validate `Authorization: Bearer <jwt>` with `JwtAuthConfiguration` and build `AuthUser`.
/// The error is the `WWW-Authenticate` challenge, which names an error only when a token was sent.
fn parse_jwt(http_context: &HttpContext, config: &JwtAuthConfiguration) -> Result<AuthUser, &'static str> {
    let auth_header = http_context.request.headers.authorization().ok_or(CHALLENGE)?;
    let mut parts = auth_header.splitn(2, char::is_whitespace);
    let scheme = parts.next().ok_or(CHALLENGE)?;
    let token = parts.next().map(str::trim).filter(|s| !s.is_empty()).ok_or(CHALLENGE)?;
    if !scheme.eq_ignore_ascii_case(BEARER_SCHEME) {
        return Err(CHALLENGE);
    }

    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[config.token_issuer.as_str()]);
    validation.set_audience(&[config.token_audience.as_str()]);
    // jsonwebtoken compares iss and aud only when the token has them, so require both.
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    validation.validate_nbf = true;

    let key = DecodingKey::from_secret(config.secret_key.as_bytes()).map_err(|_| INVALID_TOKEN_CHALLENGE)?;
    let data = decode::<JsonValue>(token, &key, &validation).map_err(|_| INVALID_TOKEN_CHALLENGE)?;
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

fn write_unauthorized(http_context: &mut HttpContext, challenge: &str) {
    http_context.response.status_code = http::StatusCode::UNAUTHORIZED;
    http_context.response.headers.insert_str(http::header::WWW_AUTHENTICATE, challenge);
    http_context.response.body = http::StatusCode::UNAUTHORIZED.canonical_reason().unwrap_or("Unauthorized").as_bytes().to_vec();
}

impl Application {
    /// Require a JWT that matches `JwtAuthConfiguration`. On success, stores `AuthUser` under `"user"`.
    /// A controller action with the attribute `anonymous = true` is also reached without a valid token, and then has no user.
    pub fn use_authorize_bearer(&mut self) -> &mut Self {
        self.use_middleware::<JwtAuthorizeMiddleware>();
        self
    }
}
