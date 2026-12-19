use serde::Deserialize;

/// `GREETING` under `[vars]` in wrangler.toml.
#[derive(Deserialize)]
pub struct GreetingOptions {
    pub text: String,
    pub punctuation: String,
}
