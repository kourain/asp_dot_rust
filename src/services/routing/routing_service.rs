use crate::services::routing::{DecodableValue, RouteType, RoutingResult, query_string::parse_query_string, routing_result::ResolvedRoute};
use crate::macros::DependencyInjectableService;
use matchit::Router;
use std::collections::HashSet;

#[derive(DependencyInjectableService)]
pub struct RoutingService {
    #[di(default)]
    pub(crate) _router: Router<RouteType>,
}

impl RoutingService {
    pub fn resolve(&self, uri: &http::Uri, _method: &http::Method) -> ResolvedRoute {
        let query_params = uri.query().map(parse_query_string).unwrap_or_default();
        let mut resolved = ResolvedRoute { query_values: query_params, ..Default::default() };
        let Ok(matched) = self._router.at(Self::normalize_path(uri.path())) else {
            return resolved;
        };
        let route = match matched.value {
            RouteType::MappeđEnpoint(route) => route,
            #[cfg(feature = "controller")]
            RouteType::ControllerEndpoint(methods) => {
                let route = match *_method {
                    http::Method::HEAD => methods.get(_method).or_else(|| methods.get(&http::Method::GET)),
                    _ => methods.get(_method),
                };
                let Some(route) = route else {
                    resolved.route_info = RoutingResult::MethodNotAllowed(methods.keys().cloned().collect());
                    return resolved;
                };
                route
            }
        };

        resolved.route_info = RoutingResult::Found(route.clone());
        // Decode after matching so an encoded slash stays inside its path segment.
        for (name, raw) in matched.params.iter() {
            let decoded = urlencoding::decode(raw).ok().map(std::borrow::Cow::into_owned);
            resolved.route_values.insert(name.to_owned(), DecodableValue::from_decoded(raw, decoded));
        }
        resolved
    }
    fn normalize_path(path: &str) -> &str {
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() && path.starts_with('/') { "/" } else { trimmed }
    }
    /// Returns `None` if no route matches the path. An empty set inside `Some`
    /// means the endpoint accepts any HTTP method. A nonempty set contains the
    /// explicitly registered methods and omits implicit HEAD-to-GET fallback.
    pub fn get_allowed_methods(&self, path: &str) -> Option<HashSet<http::Method>> {
        match self._router.at(Self::normalize_path(path)).map(|matched| matched.value) {
            #[cfg(feature = "controller")]
            Ok(RouteType::ControllerEndpoint(methods)) => Some(methods.keys().cloned().collect()),
            Ok(RouteType::MappeđEnpoint(_)) => Some(HashSet::new()),
            Err(_) => None,
        }
    }
}
