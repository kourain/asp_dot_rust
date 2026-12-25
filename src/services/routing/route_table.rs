#[cfg(feature = "controller")]
use std::sync::Arc;
use std::collections::HashMap;

use matchit::{InsertError, Params, Router};

#[cfg(feature = "controller")]
use crate::services::routing::Endpoint;
use crate::services::routing::RouteType;

/// The registered routes. `matchit` cannot look up a pattern, and removing one can leave a part of it behind,
/// so the router holds only the position of each route.
#[derive(Default)]
pub(crate) struct RouteTable {
    router: Router<usize>,
    positions: HashMap<String, usize>,
    routes: Vec<RouteType>,
}

impl RouteTable {
    pub(crate) fn insert(&mut self, pattern: &str, route: RouteType) -> Result<(), InsertError> {
        let position = self.routes.len();
        self.router.insert(pattern, position)?;
        self.positions.insert(pattern.to_owned(), position);
        self.routes.push(route);
        Ok(())
    }

    /// The endpoints of exactly this pattern by HTTP method, empty for a new pattern. `None` when one endpoint
    /// handles every method.
    #[cfg(feature = "controller")]
    pub(crate) fn methods_mut(&mut self, pattern: &str) -> Result<Option<&mut HashMap<http::Method, Arc<Endpoint>>>, InsertError> {
        if !self.positions.contains_key(pattern) {
            self.insert(pattern, RouteType::ControllerEndpoint(HashMap::new()))?;
        }
        Ok(match &mut self.routes[self.positions[pattern]] {
            RouteType::ControllerEndpoint(methods) => Some(methods),
            RouteType::MappedEnpoint(_) => None,
        })
    }

    /// The route that matches a request path, and its parameters.
    pub(crate) fn at<'path>(&self, path: &'path str) -> Option<(&RouteType, Params<'_, 'path>)> {
        let matched = self.router.at(path).ok()?;
        Some((&self.routes[*matched.value], matched.params))
    }
}
