use std::{collections::HashSet, net::IpAddr};
use uuid::Uuid;

/// Application identity and listener addresses for this run.
#[derive(Debug, Clone, Default)]
pub struct WebHostConfig {
    pub app_name: String,
    pub run_id: Uuid,
    pub ip: HashSet<IpAddr>,
    pub http_port: HashSet<u16>,
    pub https_port: HashSet<u16>,
    #[cfg(feature = "https")]
    pub(crate) tls_config: Option<std::sync::Arc<rustls::ServerConfig>>,
}
