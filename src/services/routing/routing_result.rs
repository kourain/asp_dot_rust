use crate::services::routing::Endpoint;
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Default)]
pub struct ResolvedRoute {
    pub route_info: RoutingResult,
    /// Path parameters decoded after matching.
    pub route_values: HashMap<String, Result<String, String>>,
    /// Form-decoded query parameters. Repeated keys keep their last value.
    pub query_values: HashMap<String, Result<String, String>>,
}

#[derive(Debug, Default)]
pub enum RoutingResult {
    Found(Arc<Endpoint>),
    #[default]
    NotFound,
    MethodNotAllowed(Vec<http::Method>),
}
