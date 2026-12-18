mod compression_config;
mod cors_config;
mod environment;
mod get_client_ip_config;
mod hyper_config;
mod jwt_auth_config;
mod rate_limit_config;
mod request_timeout_config;
mod startup_app_config;
mod static_file_config;
#[cfg(feature = "websocket")]
mod web_socket_options;
#[cfg(feature = "websocket")]
pub use web_socket_options::WebSocketOptions;

pub use compression_config::{CompressionConfiguration, CompressionLevel};
pub use cors_config::CorsConfiguration;
pub use environment::Environment;
pub use get_client_ip_config::GetClientIpConfiguration;
pub use hyper_config::HyperConfig;
/// The Hyper listener limits share the same configuration entry as `HyperConfig`.
pub use hyper_config::HyperConfig as HyperLimit;
pub use jwt_auth_config::JwtAuthConfiguration;
pub use rate_limit_config::RateLimitConfiguration;
pub use request_timeout_config::RequestTimeoutConfiguration;
pub use startup_app_config::StartupArgsConfiguration;
pub use static_file_config::StaticFileConfiguration;
mod app_host_config;
pub use app_host_config::WebHostConfig;
mod host_builder;
pub use host_builder::HostBuilder;
