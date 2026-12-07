use crate::services::routing::Endpoint;
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Default)]
pub struct ResolvedRoute {
    pub route_info: RoutingResult,
    /// Path parameters decoded after matching.
    pub route_values: HashMap<String, DecodableValue<String>>,
    /// Form-decoded query parameters. Repeated keys keep their last value.
    pub query_values: HashMap<String, DecodableValue<String>>,
}

#[derive(Debug, Default)]
pub enum RoutingResult {
    Found(Arc<Endpoint>),
    #[default]
    NotFound,
    MethodNotAllowed(Vec<http::Method>),
}

#[derive(Debug)]
pub struct DecodableValue<T> {
    pub value: T,
    pub is_decoded: bool,
}

impl DecodableValue<String> {
    pub(crate) fn from_decoded(raw: &str, decoded: Option<String>) -> Self {
        match decoded {
            Some(value) => Self { value, is_decoded: true },
            None => Self { value: raw.to_owned(), is_decoded: false },
        }
    }

    #[cfg(feature = "controller")]
    pub(crate) fn decoded_str(&self) -> Result<&str, &str> {
        if self.is_decoded { Ok(&self.value) } else { Err(&self.value) }
    }
}
