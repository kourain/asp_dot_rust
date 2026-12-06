use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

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
