use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[cfg(any(feature = "basic_auth", feature = "jwt_auth"))]
use crate::{http_context::HttpContext, services::routing::ANONYMOUS_ATTRIBUTE};

#[cfg(feature = "basic_auth")]
pub mod basic;
#[cfg(feature = "jwt_auth")]
pub mod bearer;

/// Authenticated principal parsed from the Authorization header and stored under `"user"`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUser {
    /// Authentication scheme: `"Basic"` or `"Bearer"`.
    pub scheme: String,
    /// Username (Basic) or subject claim (JWT).
    pub name: String,
    /// Password from Basic credentials; empty for JWT.
    pub password: String,
    /// JWT claims as JSON when scheme is Bearer; `None` for Basic.
    pub claims: Option<JsonValue>,
}

/// Tells if the matched endpoint is public. A value of another type than `bool` keeps it private.
#[cfg(any(feature = "basic_auth", feature = "jwt_auth"))]
fn allows_anonymous(http_context: &HttpContext) -> bool {
    http_context.get_endpoint().and_then(|endpoint| endpoint.metadata.get(ANONYMOUS_ATTRIBUTE)).unwrap_or(false)
}
