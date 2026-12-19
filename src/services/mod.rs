#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod app_queue;
pub mod configuration;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod memory_cache;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod openapi;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod routing;
pub mod service_provider;
