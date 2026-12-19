#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod app_queue;
pub mod configuration;
#[cfg(all(feature = "http_client", not(all(target_arch = "wasm32", target_os = "unknown"))))]
pub mod http_client;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod memory_cache;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod openapi;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod routing;
pub mod service_provider;
