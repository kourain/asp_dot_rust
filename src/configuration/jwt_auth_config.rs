use serde::Deserialize;

/// A placeholder. Everyone can read it, so `use_authorize_bearer` refuses it.
pub(crate) const PLACEHOLDER_SECRET_KEY: &str = "your_secret_key";

#[derive(Debug, Clone, Deserialize)]
pub struct JwtAuthConfiguration {
    /// The HS256 key. Set it: the pipeline does not start with the default or an empty key.
    pub secret_key: String,
    pub token_expiration_seconds: u64,
    pub token_issuer: String,
    pub token_audience: String,
}
impl Default for JwtAuthConfiguration {
    fn default() -> Self {
        Self {
            secret_key: PLACEHOLDER_SECRET_KEY.to_string(),
            token_expiration_seconds: 3600, // 1 hour
            token_issuer: "your_app".to_string(),
            token_audience: "your_audience".to_string(),
        }
    }
}