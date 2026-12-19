// private extern internal
extern crate self as asp_dot_rust;

mod route_path;

// Shared by the native server and the Cloudflare Worker build.
pub mod dependency_injection;
pub mod services;

pub type ArcAny = std::sync::Arc<dyn std::any::Any + Send + Sync + 'static>;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
include!("native.rs");

#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub mod cloudflare_worker;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub use cloudflare_worker::{Application, ApplicationBuilder, logging};
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub mod macros {
    pub use asp_dot_rust_macros::{DependencyInjectableService, di, inject};
}
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub mod third_party {
    pub use async_trait;
    pub use matchit;
    pub use regex;
    pub use serde;
    pub use tokio;
    pub use toml;
    pub use urlencoding;
    pub use worker;
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown", not(feature = "cloudflare-worker")))]
compile_error!("Enable the cloudflare-worker feature for wasm32-unknown-unknown.");
