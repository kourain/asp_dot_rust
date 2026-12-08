mod route_path;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
include!("native.rs");

#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub mod cloudflare_worker;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "cloudflare-worker"))]
pub use cloudflare_worker::Application;

#[cfg(all(target_arch = "wasm32", target_os = "unknown", not(feature = "cloudflare-worker")))]
compile_error!("Enable the cloudflare-worker feature for wasm32-unknown-unknown.");
