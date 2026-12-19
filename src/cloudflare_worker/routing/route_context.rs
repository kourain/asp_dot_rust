use crate::services::service_provider::ServiceProviderScope;
use std::{collections::HashMap, rc::Rc};
use worker::Env;

pub struct RouteContext {
    pub env: Env,
    /// The request scope: scoped services live until the response is sent.
    pub services: Rc<ServiceProviderScope>,
    params: HashMap<String, String>,
}

impl RouteContext {
    pub(in crate::cloudflare_worker) fn new(env: Env, services: Rc<ServiceProviderScope>, params: HashMap<String, String>) -> Self {
        Self { env, services, params }
    }

    /// A route parameter, decoded after matching.
    pub fn param(&self, name: &str) -> Option<&String> {
        self.params.get(name)
    }
}
